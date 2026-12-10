//! The cases `axum_contract::testing::cases` writes for each keyword (CT6, CT7, CT9, CT10).
#![cfg(feature = "testing")]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use axum_contract::Location;
use axum_contract::testing::{Wire, cases};
use serde_json::{Value, json};

/// One line per case: where, what is expected, what changed, and the value sent there.
fn listing(schema: &Value, defs: &BTreeMap<String, Value>, sample: &Value, wire: Wire) -> String {
    let mut out = String::new();
    for case in cases(schema, defs, sample, wire) {
        let (at, value) = match &case.location {
            Location::Pointer(p) => {
                let pointer = p.trim_start_matches('#');
                (p.clone(), case.input.pointer(pointer).cloned())
            }
            Location::Parameter(name) => (name.clone(), case.input.get(name).cloned()),
            Location::Parameters => ("(all)".to_owned(), None),
        };
        let value = value.map_or_else(|| "-".to_owned(), |v| v.to_string());
        let _ = writeln!(out, "{at} {:?} {} = {value}", case.expect, case.what);
    }
    out
}

fn defs() -> BTreeMap<String, Value> {
    BTreeMap::from([(
        "Inner".to_owned(),
        json!({
            "type": "object",
            "properties": { "x": { "type": "integer", "minimum": 1, "maximum": 3 } },
            "required": ["x"],
        }),
    )])
}

#[test]
#[allow(clippy::too_many_lines)] // the expected listing is long
fn ct6_each_keyword_gets_its_cases() {
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["opt", "kind"],
        "properties": {
            "opt": { "anyOf": [{ "$ref": "#/components/schemas/Inner" }, { "type": "null" }] },
            "kind": { "type": "string", "enum": ["a", "b"] },
            "one": { "type": "string", "const": "k" },
            "tagged": { "type": "string", "enum": ["ab"], "minLength": 1 },
            "fixed": { "type": "string", "const": "ab", "maxLength": 2 },
            "code": { "type": "string", "pattern": "^[a-z]+$", "maxLength": 3 },
            "mail": { "type": "string", "format": "email", "maxLength": 9 },
            "i8": { "type": "integer", "format": "int8" },
            "i16": { "type": "integer", "format": "int16" },
            "i32": { "type": "integer", "format": "int32" },
            "u8": { "type": "integer", "format": "uint8", "minimum": 0 },
            "u16": { "type": "integer", "format": "uint16", "minimum": 0 },
            "u32": { "type": "integer", "format": "uint32", "minimum": 0 },
            "t8": { "type": "integer", "format": "int8", "maximum": 127 },
            "lo": { "type": "integer", "minimum": 1, "exclusiveMinimum": 3 },
            "hi": { "type": "integer", "maximum": 10, "exclusiveMaximum": 5 },
            "frac": { "type": "number", "exclusiveMinimum": 0.5, "exclusiveMaximum": 2.5 },
            "whole": { "type": "integer", "minimum": 0.5, "maximum": 2.5 },
            "big": { "type": "integer", "maximum": 9_007_199_254_740_990_i64 },
            "mixed": { "type": ["boolean", "string", "integer"] },
            "list": { "type": "array", "items": { "type": "boolean" }, "minItems": 2, "maxItems": 2 },
        },
    });
    let sample = json!({
        "opt": { "x": 2 },
        "kind": "a",
        "list": [true, false],
    });
    let got = listing(&schema, &defs(), &sample, Wire::Json);
    assert_eq!(
        got,
        concat!(
            "#/big Reject true where integer is expected = true\n",
            "#/big Accept 9007199254740990 (on the edge: maximum 9007199254740990) = 9007199254740990\n",
            "#/big Reject 9007199254740991 (above the maximum: maximum 9007199254740990) = 9007199254740991\n",
            "#/code Reject true where string is expected = true\n",
            "#/fixed Reject a value not listed in the schema = \"__not_listed__\"\n",
            "#/frac Reject true where number is expected = true\n",
            "#/frac Accept 0.5000000000000001 (on the edge: exclusiveMinimum 0.5) = 0.5000000000000001\n",
            "#/frac Reject 0.5 (below the minimum: exclusiveMinimum 0.5) = 0.5\n",
            "#/frac Accept 2.4999999999999996 (on the edge: exclusiveMaximum 2.5) = 2.4999999999999996\n",
            "#/frac Reject 2.5 (above the maximum: exclusiveMaximum 2.5) = 2.5\n",
            "#/hi Reject true where integer is expected = true\n",
            "#/hi Accept 4 (on the edge: exclusiveMaximum 5) = 4\n",
            "#/hi Reject 5 (above the maximum: exclusiveMaximum 5) = 5\n",
            "#/i16 Reject true where integer is expected = true\n",
            "#/i16 Accept -32768 (on the edge: the integer type's range ends at -32768) = -32768\n",
            "#/i16 Reject -32769 (below the minimum: the integer type's range ends at -32768) = -32769\n",
            "#/i16 Accept 32767 (on the edge: the integer type's range ends at 32767) = 32767\n",
            "#/i16 Reject 32768 (above the maximum: the integer type's range ends at 32767) = 32768\n",
            "#/i32 Reject true where integer is expected = true\n",
            "#/i32 Accept -2147483648 (on the edge: the integer type's range ends at -2147483648) = -2147483648\n",
            "#/i32 Reject -2147483649 (below the minimum: the integer type's range ends at -2147483648) = -2147483649\n",
            "#/i32 Accept 2147483647 (on the edge: the integer type's range ends at 2147483647) = 2147483647\n",
            "#/i32 Reject 2147483648 (above the maximum: the integer type's range ends at 2147483647) = 2147483648\n",
            "#/i8 Reject true where integer is expected = true\n",
            "#/i8 Accept -128 (on the edge: the integer type's range ends at -128) = -128\n",
            "#/i8 Reject -129 (below the minimum: the integer type's range ends at -128) = -129\n",
            "#/i8 Accept 127 (on the edge: the integer type's range ends at 127) = 127\n",
            "#/i8 Reject 128 (above the maximum: the integer type's range ends at 127) = 128\n",
            "#/kind Reject a required member left out = -\n",
            "#/kind Reject a value not listed in the schema = \"__not_listed__\"\n",
            "#/list Reject true where array is expected = true\n",
            "#/list Accept 2 items (minItems 2) = [true,false]\n",
            "#/list Reject 1 item (minItems 2) = [true]\n",
            "#/list Accept 2 items (maxItems 2) = [true,false]\n",
            "#/list Reject 3 items (maxItems 2) = [true,false,true]\n",
            "#/list/0 Reject \"x\" where boolean is expected = \"x\"\n",
            "#/lo Reject true where integer is expected = true\n",
            "#/lo Accept 4 (on the edge: exclusiveMinimum 3) = 4\n",
            "#/lo Reject 3 (below the minimum: exclusiveMinimum 3) = 3\n",
            "#/mail Reject true where string is expected = true\n",
            "#/mail Reject a string that is not a valid email = \"not valid\"\n",
            "#/mixed Reject 1.5 where boolean or string or integer is expected = 1.5\n",
            "#/one Reject a value not listed in the schema = \"__not_listed__\"\n",
            "#/opt Reject a required member left out = -\n",
            "#/opt Reject true where object is expected = true\n",
            "#/opt/x Reject a required member left out = -\n",
            "#/opt/x Reject true where integer is expected = true\n",
            "#/opt/x Accept 1 (on the edge: minimum 1) = 1\n",
            "#/opt/x Reject 0 (below the minimum: minimum 1) = 0\n",
            "#/opt/x Accept 3 (on the edge: maximum 3) = 3\n",
            "#/opt/x Reject 4 (above the maximum: maximum 3) = 4\n",
            "#/t8 Reject true where integer is expected = true\n",
            "#/t8 Accept -128 (on the edge: the integer type's range ends at -128) = -128\n",
            "#/t8 Reject -129 (below the minimum: the integer type's range ends at -128) = -129\n",
            "#/t8 Accept 127 (on the edge: maximum 127) = 127\n",
            "#/t8 Reject 128 (above the maximum: maximum 127) = 128\n",
            "#/tagged Reject a value not listed in the schema = \"__not_listed__\"\n",
            "#/u16 Reject true where integer is expected = true\n",
            "#/u16 Accept 0 (on the edge: minimum 0) = 0\n",
            "#/u16 Reject -1 (below the minimum: minimum 0) = -1\n",
            "#/u16 Accept 65535 (on the edge: the integer type's range ends at 65535) = 65535\n",
            "#/u16 Reject 65536 (above the maximum: the integer type's range ends at 65535) = 65536\n",
            "#/u32 Reject true where integer is expected = true\n",
            "#/u32 Accept 0 (on the edge: minimum 0) = 0\n",
            "#/u32 Reject -1 (below the minimum: minimum 0) = -1\n",
            "#/u32 Accept 4294967295 (on the edge: the integer type's range ends at 4294967295) = 4294967295\n",
            "#/u32 Reject 4294967296 (above the maximum: the integer type's range ends at 4294967295) = 4294967296\n",
            "#/u8 Reject true where integer is expected = true\n",
            "#/u8 Accept 0 (on the edge: minimum 0) = 0\n",
            "#/u8 Reject -1 (below the minimum: minimum 0) = -1\n",
            "#/u8 Accept 255 (on the edge: the integer type's range ends at 255) = 255\n",
            "#/u8 Reject 256 (above the maximum: the integer type's range ends at 255) = 256\n",
            "#/whole Reject true where integer is expected = true\n",
            "#/whole Accept 1 (on the edge: minimum 0.5) = 1\n",
            "#/whole Reject 0 (below the minimum: minimum 0.5) = 0\n",
            "#/whole Accept 2 (on the edge: maximum 2.5) = 2\n",
            "#/whole Reject 3 (above the maximum: maximum 2.5) = 3\n",
            "#/unexpectedMember Reject a member the schema does not list = 1\n",
        )
    );
}

#[test]
fn ct7_text_inputs_get_no_string_type_cases() {
    let schema = json!({
        "type": "object",
        "required": ["n"],
        "properties": {
            "n": { "type": "integer", "minimum": 1 },
            "s": { "type": "string", "minLength": 1 },
            "l": { "type": "array", "items": { "type": "string" }, "maxItems": 1 },
        },
    });
    let sample = json!({ "n": 2, "s": "x", "l": ["a"] });
    let got = listing(&schema, &BTreeMap::new(), &sample, Wire::Text);
    assert_eq!(
        got,
        concat!(
            "n Reject a required member left out = -\n",
            "n Reject \"x\" where integer is expected = \"x\"\n",
            "n Accept 1 (on the edge: minimum 1) = 1\n",
            "n Reject 0 (below the minimum: minimum 1) = 0\n",
            "s Accept 1 character (minLength 1) = \"a\"\n",
            "s Reject 0 characters (minLength 1) = \"\"\n",
        )
    );
}

#[test]
fn ct9_a_reference_cycle_gets_no_cases() {
    let defs = BTreeMap::from([
        ("A".to_owned(), json!({ "$ref": "#/components/schemas/B" })),
        ("B".to_owned(), json!({ "$ref": "#/components/schemas/A" })),
    ]);
    let schema = json!({ "$ref": "#/components/schemas/A" });
    assert_eq!(cases(&schema, &defs, &json!({}), Wire::Json), Vec::new());
}

#[test]
fn ct10_tagged_variants_and_map_values_get_their_cases() {
    let n = json!({ "type": "integer", "minimum": 1, "maximum": 3 });
    let internal = json!({ "oneOf": [
        { "type": "object", "properties": { "kind": { "type": "string", "const": "dot" } }, "required": ["kind"] },
        { "type": "object", "properties": { "kind": { "type": "string", "const": "circle" }, "n": n }, "required": ["kind", "n"] },
    ] });
    let external = json!({ "oneOf": [
        { "type": "string", "const": "Dot" },
        { "type": "object", "properties": { "Circle": { "$ref": "#/components/schemas/Inner" } }, "required": ["Circle"], "additionalProperties": false },
        { "type": "object", "properties": { "Square": { "$ref": "#/components/schemas/Inner" } }, "required": ["Square"], "additionalProperties": false },
    ] });
    let untagged = json!({ "anyOf": [
        { "type": "object", "properties": { "n": n }, "required": ["n"] },
        { "type": "object", "properties": { "m": n }, "required": ["m"] },
    ] });
    let schema = json!({
        "type": "object",
        "properties": {
            "internal": internal,
            "external": external,
            "untagged": untagged,
            "map": { "type": "object", "additionalProperties": { "$ref": "#/components/schemas/Inner" } },
        },
    });
    let sample = json!({
        "internal": { "kind": "circle", "n": 2 },
        "external": { "Circle": { "x": 2 } },
        "untagged": { "n": 2 },
        "map": { "a": { "x": 2 } },
    });
    assert_eq!(
        listing(&schema, &defs(), &sample, Wire::Json),
        r#"#/external Reject true where object is expected = true
#/external/Circle Reject a required member left out = -
#/external/Circle Reject true where object is expected = true
#/external/Circle/x Reject a required member left out = -
#/external/Circle/x Reject true where integer is expected = true
#/external/Circle/x Accept 1 (on the edge: minimum 1) = 1
#/external/Circle/x Reject 0 (below the minimum: minimum 1) = 0
#/external/Circle/x Accept 3 (on the edge: maximum 3) = 3
#/external/Circle/x Reject 4 (above the maximum: maximum 3) = 4
#/external/unexpectedMember Reject a member the schema does not list = 1
#/internal Reject true where object is expected = true
#/internal/kind Reject a required member left out = -
#/internal/kind Reject a value not listed in the schema = "__not_listed__"
#/internal/n Reject a required member left out = -
#/internal/n Reject true where integer is expected = true
#/internal/n Accept 1 (on the edge: minimum 1) = 1
#/internal/n Reject 0 (below the minimum: minimum 1) = 0
#/internal/n Accept 3 (on the edge: maximum 3) = 3
#/internal/n Reject 4 (above the maximum: maximum 3) = 4
#/map Reject true where object is expected = true
#/map/a Reject true where object is expected = true
#/map/a/x Reject a required member left out = -
#/map/a/x Reject true where integer is expected = true
#/map/a/x Accept 1 (on the edge: minimum 1) = 1
#/map/a/x Reject 0 (below the minimum: minimum 1) = 0
#/map/a/x Accept 3 (on the edge: maximum 3) = 3
#/map/a/x Reject 4 (above the maximum: maximum 3) = 4
"#
    );
}
