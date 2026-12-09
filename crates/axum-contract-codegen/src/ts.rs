//! JSON Schema (the subset schemars and `#[derive(Problem)]` produce) to TypeScript types.

use std::fmt::Write as _;

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::CodegenError;
use crate::names::{doc_comment, property_key, string_literal};

/// Keywords that only describe or constrain values: a TypeScript type has no place for them.
/// zod and valibot read the constraints; types ignore them.
const IGNORED: &[&str] = &[
    "$schema",
    "$comment",
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "readOnly",
    "writeOnly",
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
    "minProperties",
    "maxProperties",
    "contentEncoding",
    "contentMediaType",
];

/// Keywords that shape the type.
const STRUCTURAL: &[&str] = &[
    "$ref",
    "type",
    "enum",
    "const",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "prefixItems",
    "anyOf",
    "oneOf",
    "allOf",
];

/// Writes TypeScript types for schemas, resolving `$ref`s to the names in `names`.
pub struct Emitter<'a> {
    /// Schema name in the contract → TypeScript type name.
    pub names: &'a BTreeMap<String, String>,
}

impl Emitter<'_> {
    /// The TypeScript type of `schema`. `at` is the schema's JSON Pointer in `contract.json`,
    /// for errors; `indent` is the indentation of the line the type starts on.
    pub fn ty(&self, schema: &Value, at: &str, indent: &str) -> Result<String, CodegenError> {
        let object = match schema {
            Value::Bool(true) => return Ok("unknown".to_owned()),
            Value::Bool(false) => return Ok("never".to_owned()),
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
            .find(|k| !IGNORED.contains(&k.as_str()) && !STRUCTURAL.contains(&k.as_str()))
        {
            return Err(CodegenError::unsupported(
                &format!("{at}/{keyword}"),
                keyword,
            ));
        }
        if let Some(reference) = object.get("$ref") {
            return self.reference(reference, &format!("{at}/$ref"));
        }
        if let Some(value) = object.get("const") {
            return Ok(literal(value));
        }
        if let Some(values) = object.get("enum") {
            let Some(values) = values.as_array() else {
                return Err(CodegenError::unsupported(
                    &format!("{at}/enum"),
                    "a non-array enum",
                ));
            };
            return Ok(union(values.iter().map(literal).collect()));
        }
        let mut parts = Vec::new();
        if object.contains_key("type") || object.contains_key("properties") {
            parts.push(self.typed(object, at, indent)?);
        }
        for keyword in ["anyOf", "oneOf", "allOf"] {
            let Some(branches) = object.get(keyword) else {
                continue;
            };
            let Some(branches) = branches.as_array() else {
                return Err(CodegenError::unsupported(
                    &format!("{at}/{keyword}"),
                    keyword,
                ));
            };
            let branches = branches
                .iter()
                .enumerate()
                .map(|(i, branch)| self.ty(branch, &format!("{at}/{keyword}/{i}"), indent))
                .collect::<Result<Vec<_>, _>>()?;
            parts.push(if keyword == "allOf" {
                branches
                    .iter()
                    .map(|b| parenthesize(b))
                    .collect::<Vec<_>>()
                    .join(" & ")
            } else {
                union(branches)
            });
        }
        Ok(match parts.len() {
            0 => "unknown".to_owned(),
            1 => parts.remove(0),
            _ => parts
                .into_iter()
                .map(|p| parenthesize(&p))
                .collect::<Vec<_>>()
                .join(" & "),
        })
    }

    fn reference(&self, reference: &Value, at: &str) -> Result<String, CodegenError> {
        reference
            .as_str()
            .and_then(|r| r.strip_prefix("#/components/schemas/"))
            .and_then(|name| self.names.get(name))
            .cloned()
            .ok_or_else(|| CodegenError::unsupported(at, "a $ref outside #/components/schemas"))
    }

    /// The type from `type` (one or a list) and, for objects, `properties`.
    fn typed(
        &self,
        object: &Map<String, Value>,
        at: &str,
        indent: &str,
    ) -> Result<String, CodegenError> {
        let types: Vec<&str> = match object.get("type") {
            None => vec!["object"],
            Some(Value::String(t)) => vec![t.as_str()],
            Some(Value::Array(types)) => types.iter().filter_map(Value::as_str).collect(),
            Some(_) => return Err(CodegenError::unsupported(&format!("{at}/type"), "type")),
        };
        let members = types
            .iter()
            .map(|t| match *t {
                "string" => Ok("string".to_owned()),
                "integer" | "number" => Ok("number".to_owned()),
                "boolean" => Ok("boolean".to_owned()),
                "null" => Ok("null".to_owned()),
                "array" => self.array(object, at, indent),
                "object" => self.object(object, at, indent),
                other => Err(CodegenError::unsupported(&format!("{at}/type"), other)),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(union(members))
    }

    fn array(
        &self,
        object: &Map<String, Value>,
        at: &str,
        indent: &str,
    ) -> Result<String, CodegenError> {
        let rest = match object.get("items") {
            None => Some("unknown".to_owned()),
            Some(Value::Bool(false)) => None,
            Some(items) => Some(self.ty(items, &format!("{at}/items"), indent)?),
        };
        let Some(prefix) = object.get("prefixItems") else {
            return Ok(format!(
                "{}[]",
                parenthesize(rest.as_deref().unwrap_or("never"))
            ));
        };
        let Some(prefix) = prefix.as_array() else {
            return Err(CodegenError::unsupported(
                &format!("{at}/prefixItems"),
                "prefixItems",
            ));
        };
        let mut items = prefix
            .iter()
            .enumerate()
            .map(|(i, item)| self.ty(item, &format!("{at}/prefixItems/{i}"), indent))
            .collect::<Result<Vec<_>, _>>()?;
        // schemars closes a tuple with `maxItems` rather than `items: false`.
        let closed = object.get("maxItems").and_then(Value::as_u64) == Some(prefix.len() as u64);
        if let Some(rest) = rest.filter(|_| !closed) {
            items.push(format!("...{}[]", parenthesize(&rest)));
        }
        Ok(format!("[{}]", items.join(", ")))
    }

    fn object(
        &self,
        object: &Map<String, Value>,
        at: &str,
        indent: &str,
    ) -> Result<String, CodegenError> {
        let extra = match object.get("additionalProperties") {
            None | Some(Value::Bool(true)) => Some("unknown".to_owned()),
            Some(Value::Bool(false)) => None,
            Some(schema) => Some(self.ty(schema, &format!("{at}/additionalProperties"), indent)?),
        };
        let Some(properties) = object.get("properties").and_then(Value::as_object) else {
            return Ok(format!(
                "Record<string, {}>",
                extra.as_deref().unwrap_or("never")
            ));
        };
        let required: Vec<&str> = object
            .get("required")
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let inner = format!("{indent}  ");
        let mut out = String::from("{\n");
        for (key, schema) in properties {
            let pointer_key = key.replace('~', "~0").replace('/', "~1");
            let ty = self.ty(schema, &format!("{at}/properties/{pointer_key}"), &inner)?;
            out.push_str(&doc_comment(
                schema.get("description").and_then(Value::as_str),
                &inner,
            ));
            let optional = if required.contains(&key.as_str()) {
                ""
            } else {
                "?"
            };
            let _ = writeln!(out, "{inner}{}{optional}: {ty};", property_key(key));
        }
        // Only an explicit schema for additional members is worth an index signature: by
        // default JSON Schema allows any member, which a plain object type already accepts.
        if let Some(schema) = object.get("additionalProperties").filter(|s| s.is_object()) {
            let ty = self.ty(schema, &format!("{at}/additionalProperties"), &inner)?;
            let _ = writeln!(out, "{inner}[key: string]: {ty} | undefined;");
        }
        out.push_str(indent);
        out.push('}');
        Ok(out)
    }
}

/// A TypeScript literal type for a JSON value.
#[must_use]
pub fn literal(value: &Value) -> String {
    match value {
        Value::String(s) => string_literal(s),
        other => other.to_string(),
    }
}

/// `members` as a union, without repeats; `never` when there are none.
fn union(members: Vec<String>) -> String {
    let mut seen: Vec<String> = Vec::new();
    for member in members {
        if !seen.contains(&member) {
            seen.push(member);
        }
    }
    if seen.is_empty() {
        return "never".to_owned();
    }
    seen.join(" | ")
}

/// `ty` in parentheses when it is a bare union or intersection, so `[]` or `&` binds to the
/// whole of it. String literals and nested brackets are skipped over.
#[must_use]
pub fn parenthesize(ty: &str) -> String {
    let mut depth = 0i32;
    let mut chars = ty.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '(' | '{' | '[' | '<' => depth += 1,
            ')' | '}' | ']' | '>' => depth -= 1,
            '|' | '&' if depth == 0 => return format!("({ty})"),
            _ => {}
        }
    }
    ty.to_owned()
}
