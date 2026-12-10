//! zod.ts and valibot.ts for hand-written contracts: each JSON Schema form, each constraint,
//! the helpers, and the order schemas are written in.

use axum_contract::Contract;
use std::collections::{BTreeMap, BTreeSet};

use axum_contract_codegen::__private::{Lib, Writer};
use axum_contract_codegen::{CodegenError, File, Targets, generate};
use serde_json::{Value, json};

fn contract(value: Value) -> Contract {
    serde_json::from_value(value).unwrap()
}

#[allow(clippy::needless_pass_by_value)] // callers pass json!(...) literals
fn files(schemas: Value) -> Result<Vec<File>, CodegenError> {
    let c = contract(json!({ "operations": [], "problems": [], "schemas": schemas }));
    generate(&c, &Targets::new("").zod(true).valibot(true))
}

/// The file named `name` among `files`.
fn file<'a>(files: &'a [File], name: &str) -> &'a str {
    &files.iter().find(|f| f.name == name).unwrap().contents
}

/// The zod and valibot expressions for one schema named `S`.
#[allow(clippy::needless_pass_by_value)] // callers pass json!(...) literals
fn emit(schema: Value) -> (String, String) {
    let files = files(json!({ "S": schema })).unwrap();
    let pick = |name: &str| {
        let text = file(&files, name);
        let start = text.find("export const S = ").unwrap() + "export const S = ".len();
        let end = text[start..].find(" satisfies ").unwrap() + start;
        text[start..end].to_owned()
    };
    (pick("zod.ts"), pick("valibot.ts"))
}

/// What one library's writer refuses in `schema`, called directly: `generate` writes types.ts
/// first, which refuses most of these before the writer sees them.
#[allow(clippy::needless_pass_by_value)]
fn writer_refuses(lib: Lib, schema: Value) -> (String, String) {
    let names = BTreeMap::from([("S".to_owned(), "S".to_owned())]);
    let defined = BTreeSet::new();
    let writer = Writer {
        lib,
        names: &names,
        defined: &defined,
    };
    match writer.expr(&schema, "/schemas/S").unwrap_err() {
        CodegenError::Unsupported { at, keyword } => (at, keyword),
        other => panic!("{other}"),
    }
}

/// ZV1: each JSON Schema form and constraint, in zod and in valibot.
#[test]
#[allow(clippy::too_many_lines)] // one table of cases
fn zv1_forms() {
    let cases = [
        (json!(true), "z.unknown()", "v.unknown()"),
        (json!(false), "z.never()", "v.never()"),
        (json!({ "description": "x" }), "z.unknown()", "v.unknown()"),
        (json!({ "type": "string" }), "text()", "text()"),
        (
            json!({ "type": "string", "minLength": 1, "maxLength": 5, "pattern": "^a\"$" }),
            "text().min(1).max(5).regex(new RegExp(\"^a\\\"$\", \"u\"))",
            "v.pipe(text(), v.check((s) => chars(s) >= 1, \"too few characters\"), v.check((s) => chars(s) <= 5, \"too many characters\"), v.regex(new RegExp(\"^a\\\"$\", \"u\")))",
        ),
        (
            json!({ "type": "string", "format": "email", "maxLength": 9 }),
            "text().max(9).refine(isEmail, \"Invalid email address\")",
            "v.pipe(text(), v.check((s) => chars(s) <= 9, \"too many characters\"), v.check(isEmail, \"Invalid email address\"))",
        ),
        (
            json!({ "type": "string", "format": "uri" }),
            "z.url().refine(wellFormed, \"Invalid string: lone surrogate\")",
            "v.pipe(text(), v.url())",
        ),
        (
            json!({ "type": "string", "format": "url" }),
            "z.url().refine(wellFormed, \"Invalid string: lone surrogate\")",
            "v.pipe(text(), v.url())",
        ),
        (
            json!({ "type": "string", "format": "uuid" }),
            "z.uuid().refine(wellFormed, \"Invalid string: lone surrogate\")",
            "v.pipe(text(), v.uuid())",
        ),
        (
            json!({ "type": "string", "format": "date-time" }),
            "z.iso.datetime({ offset: true }).refine(wellFormed, \"Invalid string: lone surrogate\")",
            "v.pipe(text(), v.isoTimestamp())",
        ),
        (
            json!({ "type": "string", "format": "date" }),
            "z.iso.date().refine(wellFormed, \"Invalid string: lone surrogate\")",
            "v.pipe(text(), v.isoDate())",
        ),
        (
            json!({ "type": "string", "format": "ipv4" }),
            "z.ipv4().refine(wellFormed, \"Invalid string: lone surrogate\")",
            "v.pipe(text(), v.ipv4())",
        ),
        (
            json!({ "type": "string", "format": "ipv6" }),
            "z.ipv6().refine(wellFormed, \"Invalid string: lone surrogate\")",
            "v.pipe(text(), v.ipv6())",
        ),
        (
            json!({ "type": "integer" }),
            "z.number().refine(Number.isInteger, \"Invalid input: expected int\")",
            "v.pipe(v.number(), v.integer())",
        ),
        (json!({ "type": "number" }), "z.number()", "v.number()"),
        (json!({ "type": "boolean" }), "z.boolean()", "v.boolean()"),
        (json!({ "type": "null" }), "z.null()", "v.null()"),
        (
            json!({ "type": ["string", "null"] }),
            "z.nullable(text())",
            "v.nullable(text())",
        ),
        (json!({ "type": ["null"] }), "z.null()", "v.null()"),
        (
            json!({ "type": ["string", "boolean"] }),
            "z.union([text(), z.boolean()])",
            "v.union([text(), v.boolean()])",
        ),
        (
            json!({ "const": "a" }),
            "z.literal(\"a\")",
            "v.literal(\"a\")",
        ),
        (json!({ "const": null }), "z.null()", "v.null()"),
        (
            json!({ "enum": ["a", "b"] }),
            "z.enum([\"a\", \"b\"])",
            "v.picklist([\"a\", \"b\"])",
        ),
        (
            json!({ "enum": ["a", 1, null] }),
            "z.union([z.literal(\"a\"), z.literal(1), z.null()])",
            "v.union([v.literal(\"a\"), v.literal(1), v.null()])",
        ),
        (json!({ "enum": [] }), "z.never()", "v.never()"),
        (
            json!({ "enum": ["a", "a"] }),
            "z.enum([\"a\", \"a\"])",
            "v.picklist([\"a\", \"a\"])",
        ),
        (json!({ "enum": [1, 1] }), "z.literal(1)", "v.literal(1)"),
        (json!({ "anyOf": [] }), "z.never()", "v.never()"),
        (
            json!({ "anyOf": [{ "type": "string" }, { "type": "null" }] }),
            "z.union([text(), z.null()])",
            "v.union([text(), v.null()])",
        ),
        (
            json!({ "allOf": [{ "type": "string" }, { "minLength": 1 }, true] }),
            "z.intersection(z.intersection(text(), z.unknown()), z.unknown())",
            "v.intersect([text(), v.unknown(), v.unknown()])",
        ),
        (
            json!({ "type": "string", "oneOf": [{ "type": "string" }, { "type": "null" }] }),
            "z.intersection(text(), z.union([text(), z.null()]))",
            "v.intersect([text(), v.union([text(), v.null()])])",
        ),
    ];
    for (schema, zod, valibot) in cases {
        assert_eq!(
            emit(schema.clone()),
            (zod.to_owned(), valibot.to_owned()),
            "{schema}"
        );
    }
}

/// ZV2: numbers: explicit bounds, and the bounds a narrow integer type adds on its own.
#[test]
fn zv2_numbers() {
    let cases = [
        (
            json!({ "type": "integer", "format": "uint8" }),
            "z.int().gte(0).lte(255)",
            "v.pipe(v.number(), v.integer(), v.minValue(0), v.maxValue(255))",
        ),
        (
            json!({ "type": "integer", "format": "int8" }),
            "z.int().gte(-128).lte(127)",
            "v.pipe(v.number(), v.integer(), v.minValue(-128), v.maxValue(127))",
        ),
        (
            json!({ "type": "integer", "format": "uint16" }),
            "z.int().gte(0).lte(65535)",
            "v.pipe(v.number(), v.integer(), v.minValue(0), v.maxValue(65535))",
        ),
        (
            json!({ "type": "integer", "format": "int16" }),
            "z.int().gte(-32768).lte(32767)",
            "v.pipe(v.number(), v.integer(), v.minValue(-32768), v.maxValue(32767))",
        ),
        (
            json!({ "type": "integer", "format": "uint32" }),
            "z.int().gte(0).lte(4294967295)",
            "v.pipe(v.number(), v.integer(), v.minValue(0), v.maxValue(4294967295))",
        ),
        (
            json!({ "type": "integer", "format": "int32" }),
            "z.int().gte(-2147483648).lte(2147483647)",
            "v.pipe(v.number(), v.integer(), v.minValue(-2147483648), v.maxValue(2147483647))",
        ),
        (
            json!({ "type": "integer", "format": "int64" }),
            "z.number().refine(Number.isInteger, \"Invalid input: expected int\").gte(-9223372036854776000).lte(9223372036854775000)",
            "v.pipe(v.number(), v.integer(), v.minValue(-9223372036854776000), v.maxValue(9223372036854775000))",
        ),
        (
            json!({ "type": "integer", "format": "uint64", "minimum": 0 }),
            "z.number().refine(Number.isInteger, \"Invalid input: expected int\").gte(0).lte(18446744073709550000)",
            "v.pipe(v.number(), v.integer(), v.minValue(0), v.maxValue(18446744073709550000))",
        ),
        // The tighter of the rule and the type wins, on each side.
        // On a tie the rule's own spelling is kept.
        (
            json!({ "type": "integer", "format": "int8", "minimum": -128.0, "maximum": 127.0 }),
            "z.int().gte(-128.0).lte(127.0)",
            "v.pipe(v.number(), v.integer(), v.minValue(-128.0), v.maxValue(127.0))",
        ),
        (
            json!({ "type": "integer", "format": "int8", "minimum": -200, "maximum": 100 }),
            "z.int().gte(-128).lte(100)",
            "v.pipe(v.number(), v.integer(), v.minValue(-128), v.maxValue(100))",
        ),
        (
            json!({ "type": "integer", "format": "int8", "minimum": -5, "maximum": 200 }),
            "z.int().gte(-5).lte(127)",
            "v.pipe(v.number(), v.integer(), v.minValue(-5), v.maxValue(127))",
        ),
        (
            json!({ "type": "integer", "format": "int8", "minimum": -128, "maximum": 127 }),
            "z.int().gte(-128).lte(127)",
            "v.pipe(v.number(), v.integer(), v.minValue(-128), v.maxValue(127))",
        ),
        (
            json!({ "type": "number", "format": "double", "minimum": 0.5, "maximum": 1e3 }),
            "z.number().gte(0.5).lte(1000.0)",
            "v.pipe(v.number(), v.minValue(0.5), v.maxValue(1000.0))",
        ),
        (
            json!({ "type": "number", "format": "float", "exclusiveMinimum": 0, "exclusiveMaximum": 1.5, "multipleOf": 0.5 }),
            "z.number().gt(0).lt(1.5).multipleOf(0.5)",
            "v.pipe(v.number(), v.gtValue(0), v.ltValue(1.5), v.multipleOf(0.5))",
        ),
        (
            json!({ "type": "number", "minimum": "1" }),
            "z.number()",
            "v.number()",
        ),
    ];
    for (schema, zod, valibot) in cases {
        assert_eq!(
            emit(schema.clone()),
            (zod.to_owned(), valibot.to_owned()),
            "{schema}"
        );
    }
}

/// ZV3: arrays, sets (bounds on distinct items, repeats allowed) and tuples.
#[test]
fn zv3_arrays() {
    let cases = [
        (
            json!({ "type": "array" }),
            "z.array(z.unknown())",
            "v.array(v.unknown())",
        ),
        (
            json!({ "type": "array", "items": false }),
            "z.array(z.never())",
            "v.array(v.never())",
        ),
        (
            json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 2 }),
            "z.array(text()).min(1).max(2)",
            "v.pipe(v.array(text()), v.minLength(1), v.maxLength(2))",
        ),
        (
            json!({ "type": "array", "items": { "type": "string" }, "uniqueItems": true, "minItems": 1, "maxItems": 2 }),
            "z.array(text()).refine((a) => distinct(a) >= 1, \"too few distinct items\").refine((a) => distinct(a) <= 2, \"too many distinct items\")",
            "v.pipe(v.array(text()), v.check((a) => distinct(a) >= 1, \"too few distinct items\"), v.check((a) => distinct(a) <= 2, \"too many distinct items\"))",
        ),
        (
            json!({ "type": "array", "uniqueItems": true }),
            "z.array(z.unknown())",
            "v.array(v.unknown())",
        ),
        (
            json!({ "type": "array", "uniqueItems": false, "maxItems": 2 }),
            "z.array(z.unknown()).max(2)",
            "v.pipe(v.array(v.unknown()), v.maxLength(2))",
        ),
        (
            json!({ "type": "array", "prefixItems": [{ "type": "string" }, { "type": "boolean" }], "minItems": 2, "maxItems": 2 }),
            "z.tuple([text(), z.boolean()])",
            "v.strictTuple([text(), v.boolean()])",
        ),
        (
            json!({ "type": "array", "prefixItems": [{ "type": "string" }], "items": { "type": "null" }, "minItems": 1 }),
            "z.tuple([text()], z.null())",
            "v.tupleWithRest([text()], v.null())",
        ),
        (
            json!({ "type": "array", "prefixItems": [{ "type": "string" }], "minItems": 1, "maxItems": 3 }),
            "z.tuple([text()], z.unknown())",
            "v.tupleWithRest([text()], v.unknown())",
        ),
        (
            json!({ "type": "array", "prefixItems": [{ "type": "string" }], "items": false, "uniqueItems": true }),
            "z.tuple([text()])",
            "v.strictTuple([text()])",
        ),
    ];
    for (schema, zod, valibot) in cases {
        assert_eq!(
            emit(schema.clone()),
            (zod.to_owned(), valibot.to_owned()),
            "{schema}"
        );
    }
}

/// ZV4: objects (open, closed, with a rest schema, records) and discriminated unions.
#[test]
fn zv4_objects() {
    let branch = |k: &str, extra: Value| {
        let mut properties = json!({ "k": { "const": k } });
        properties
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({ "type": "object", "properties": properties, "required": ["k"] })
    };
    let cases = [
        (
            json!({ "type": "object", "properties": { "a": { "type": "string" }, "b-c": { "type": "boolean" } }, "required": ["a"] }),
            "z.object({ a: text(), \"b-c\": z.boolean().exactOptional() })",
            "v.object({ a: text(), \"b-c\": v.exactOptional(v.boolean()) })",
        ),
        (
            json!({ "properties": { "a": true }, "additionalProperties": true }),
            "z.object({ a: z.unknown().exactOptional() })",
            "noArray(v.object({ a: v.exactOptional(v.unknown()) }))",
        ),
        (
            json!({ "type": "object", "properties": { "a": true }, "additionalProperties": false, "required": ["a"] }),
            "z.strictObject({ a: z.unknown() })",
            "v.strictObject({ a: v.unknown() })",
        ),
        (
            json!({ "type": "object", "properties": {}, "additionalProperties": { "type": "null" } }),
            "z.object({  }).catchall(z.null())",
            "noArray(v.objectWithRest({  }, v.null()))",
        ),
        (
            json!({ "type": "object" }),
            "z.record(text(), z.unknown())",
            "noArray(v.record(text(), v.unknown()))",
        ),
        (
            json!({ "type": "object", "additionalProperties": false }),
            "z.record(text(), z.never())",
            "noArray(v.record(text(), v.never()))",
        ),
        (
            json!({ "type": "object", "additionalProperties": { "type": "null" } }),
            "z.record(text(), z.null())",
            "noArray(v.record(text(), v.null()))",
        ),
        (
            json!({ "oneOf": [branch("a", json!({})), branch("b", json!({ "x": { "type": "null" } }))] }),
            "z.discriminatedUnion(\"k\", [z.object({ k: z.literal(\"a\") }), z.object({ k: z.literal(\"b\"), x: z.null().exactOptional() })])",
            "v.variant(\"k\", [v.object({ k: v.literal(\"a\") }), v.object({ k: v.literal(\"b\"), x: v.exactOptional(v.null()) })])",
        ),
        // Not discriminated: a repeated value, a missing `required`, a non-const first member.
        (
            json!({ "anyOf": [branch("a", json!({})), branch("a", json!({ "x": true }))] }),
            "z.union([z.object({ k: z.literal(\"a\") }), z.object({ k: z.literal(\"a\"), x: z.unknown().exactOptional() })])",
            "v.union([v.object({ k: v.literal(\"a\") }), v.object({ k: v.literal(\"a\"), x: v.exactOptional(v.unknown()) })])",
        ),
        (
            json!({ "anyOf": [branch("a", json!({})), { "properties": { "k": { "const": "b" } } }] }),
            "z.union([z.object({ k: z.literal(\"a\") }), z.object({ k: z.literal(\"b\").exactOptional() })])",
            "v.union([v.object({ k: v.literal(\"a\") }), noArray(v.object({ k: v.exactOptional(v.literal(\"b\")) }))])",
        ),
        (
            json!({ "anyOf": [
                { "properties": { "a": true, "k": { "const": "a" } }, "required": ["a", "k"] },
                { "properties": { "a": true, "k": { "const": "b" } }, "required": ["a", "k"] },
            ] }),
            "z.discriminatedUnion(\"k\", [z.object({ a: z.unknown(), k: z.literal(\"a\") }), z.object({ a: z.unknown(), k: z.literal(\"b\") })])",
            "v.variant(\"k\", [v.object({ a: v.unknown(), k: v.literal(\"a\") }), v.object({ a: v.unknown(), k: v.literal(\"b\") })])",
        ),
        (
            json!({ "anyOf": [{ "type": "string" }, { "type": "null" }] }),
            "z.union([text(), z.null()])",
            "v.union([text(), v.null()])",
        ),
    ];
    for (schema, zod, valibot) in cases {
        assert_eq!(
            emit(schema.clone()),
            (zod.to_owned(), valibot.to_owned()),
            "{schema}"
        );
    }
}

/// ZV5: what only the writers refuse (types.ts has a form for it), and what they refuse when
/// called on their own.
#[test]
fn zv5_refusals() {
    for (schema, at, keyword) in [
        (
            json!({ "type": "string", "format": "hostname" }),
            "/schemas/S/format",
            "format hostname",
        ),
        (
            json!({ "type": "integer", "format": "int128" }),
            "/schemas/S/format",
            "format int128",
        ),
        (
            json!({ "type": "number", "format": "decimal" }),
            "/schemas/S/format",
            "format decimal",
        ),
    ] {
        let error = files(json!({ "S": schema })).unwrap_err();
        let CodegenError::Unsupported { at: a, keyword: k } = &error else {
            panic!("{error}")
        };
        assert_eq!((a.as_str(), k.as_str()), (at, keyword), "{schema}");
    }
    for lib in [Lib::Zod, Lib::Valibot] {
        for (schema, at, keyword) in [
            (json!(3), "/schemas/S", "a schema that is not an object"),
            (json!({ "not": {} }), "/schemas/S/not", "not"),
            (
                json!({ "$ref": "#/components/schemas/X" }),
                "/schemas/S/$ref",
                "a $ref outside #/components/schemas",
            ),
            (
                json!({ "$ref": "#/$defs/S" }),
                "/schemas/S/$ref",
                "a $ref outside #/components/schemas",
            ),
            (
                json!({ "$ref": 1 }),
                "/schemas/S/$ref",
                "a $ref outside #/components/schemas",
            ),
            (
                json!({ "enum": "a" }),
                "/schemas/S/enum",
                "a non-array enum",
            ),
            (json!({ "type": 1 }), "/schemas/S/type", "type"),
            (json!({ "type": "decimal" }), "/schemas/S/type", "decimal"),
            (json!({ "oneOf": {} }), "/schemas/S/oneOf", "oneOf"),
            (
                json!({ "allOf": [{ "not": {} }] }),
                "/schemas/S/allOf/0/not",
                "not",
            ),
            (
                json!({ "type": "array", "prefixItems": {} }),
                "/schemas/S/prefixItems",
                "prefixItems",
            ),
            (
                json!({ "type": "array", "prefixItems": [{ "not": {} }] }),
                "/schemas/S/prefixItems/0/not",
                "not",
            ),
            (
                json!({ "type": "array", "items": { "not": {} } }),
                "/schemas/S/items/not",
                "not",
            ),
            (
                json!({ "properties": { "a/~": { "not": {} } } }),
                "/schemas/S/properties/a~1~0/not",
                "not",
            ),
            (
                json!({ "type": "object", "additionalProperties": { "not": {} } }),
                "/schemas/S/additionalProperties/not",
                "not",
            ),
        ] {
            assert_eq!(
                writer_refuses(lib, schema.clone()),
                (at.to_owned(), keyword.to_owned()),
                "{schema}"
            );
        }
    }
}

/// ZV6: a schema comes after the schemas it refers to; a cycle is lazy and annotated, since
/// `satisfies` cannot type a const that refers to itself.
#[test]
fn zv6_order_and_cycles() {
    let r = |name: &str| json!({ "$ref": format!("#/components/schemas/{name}") });
    let files = files(json!({
        "A": { "type": "object", "properties": { "b": r("B") }, "required": ["b"] },
        "B": { "type": "array", "items": r("C") },
        "C": { "type": "string" },
        "D": { "anyOf": [r("E"), { "type": "null" }] },
        "E": { "type": "boolean" },
        "Node": { "type": "object", "properties": { "next": { "type": ["object", "null"], "properties": { "n": r("Node") } } } },
    }))
    .unwrap();
    let zod = file(&files, "zod.ts");
    let at = |name: &str| zod.find(&format!("export const {name}")).unwrap();
    assert!(at("C") < at("B") && at("B") < at("A"), "{zod}");
    assert!(at("E") < at("D"), "{zod}"); // a $ref inside a list counts too
    assert!(
        zod.contains("export const D = z.union([E, z.null()]) satisfies"),
        "{zod}"
    );
    assert!(
        zod.contains("export const A = z.object({ b: B }) satisfies z.ZodType<T.A>;"),
        "{zod}"
    );
    assert!(zod.contains("export const Node: z.ZodType<T.Node> = z.object({ next: z.nullable(z.object({ n: z.lazy(() => Node).exactOptional() })).exactOptional() });"), "{zod}");
    let valibot = file(&files, "valibot.ts");
    assert!(valibot.contains("export const Node: v.GenericSchema<T.Node> = noArray(v.object({ next: v.exactOptional(v.nullable(noArray(v.object({ n: v.exactOptional(v.lazy(() => Node)) })))) }));"), "{valibot}");
    assert!(
        valibot.contains("export const B = v.array(C) satisfies v.GenericSchema<T.B>;"),
        "{valibot}"
    );
}

/// ZV7: each helper is written once, only into files that call it.
#[test]
fn zv7_helpers() {
    let plain = files(json!({ "S": { "type": "string" } })).unwrap();
    for name in ["zod.ts", "valibot.ts"] {
        let text = file(&plain, name);
        for helper in [
            "const chars",
            "const distinct",
            "const isEmail",
            "const isIpv6",
        ] {
            assert!(!text.contains(helper), "{name}: {helper}");
        }
    }
    let all = files(json!({
        "S": { "type": "string", "format": "email", "maxLength": 3 },
        "L": { "type": "array", "uniqueItems": true, "maxItems": 3 },
    }))
    .unwrap();
    for (name, helpers) in [
        (
            "zod.ts",
            &["const distinct", "const isEmail", "const isIpv6"][..],
        ),
        (
            "valibot.ts",
            &[
                "const chars",
                "const distinct",
                "const isEmail",
                "const isIpv6",
            ][..],
        ),
    ] {
        let text = file(&all, name);
        for helper in helpers {
            assert_eq!(text.matches(helper).count(), 1, "{name}: {helper}");
            assert!(
                text.find(helper) < text.find("export const"),
                "{name}: {helper}"
            );
        }
    }
    assert!(!file(&all, "zod.ts").contains("const chars"));
}

/// ZV8: the wire shapes types.ts follows: a tag next to a `$ref`, `null` outside an
/// intersection, a `const` beside its `type`, and maps with non-string keys.
#[test]
fn zv8_wire_shapes() {
    let cases = [
        (
            json!({ "type": ["object", "null"], "properties": {}, "oneOf": [{ "type": "string" }] }),
            "z.nullable(z.intersection(z.object({  }), text()))",
            "v.nullable(v.intersect([noArray(v.object({  })), text()]))",
        ),
        (json!({ "type": ["null"] }), "z.null()", "v.null()"),
        (
            json!({ "type": "string", "const": "a" }),
            "z.literal(\"a\")",
            "v.literal(\"a\")",
        ),
        (
            json!({ "type": ["string", "null"], "enum": ["a", null] }),
            "z.union([z.literal(\"a\"), z.null()])",
            "v.union([v.literal(\"a\"), v.null()])",
        ),
        (
            json!({ "type": "object", "patternProperties": { "^\\d+$": { "type": "string" } } }),
            "z.record(text().regex(/^(?:0|[1-9][0-9]*)$/), text())",
            "noArray(v.record(v.pipe(text(), v.regex(/^(?:0|[1-9][0-9]*)$/)), text()))",
        ),
        (
            json!({ "type": "object", "patternProperties": { "^a$": { "type": "string" }, "^b$": { "type": "null" } } }),
            "z.record(text(), z.union([text(), z.null()]))",
            "noArray(v.record(text(), v.union([text(), v.null()])))",
        ),
        (
            json!({ "type": "object", "patternProperties": { "^a$": { "type": "string" } }, "additionalProperties": { "type": "null" } }),
            "z.record(text(), z.union([text(), z.null()]))",
            "noArray(v.record(text(), v.union([text(), v.null()])))",
        ),
        (
            json!({ "type": "object", "properties": { "n": true }, "required": ["n"], "patternProperties": { "^a$": { "type": "string" } }, "additionalProperties": false }),
            "z.object({ n: z.unknown() }).catchall(text())",
            "v.objectWithRest({ n: v.unknown() }, text())",
        ),
    ];
    for (schema, zod, valibot) in cases {
        assert_eq!(
            emit(schema.clone()),
            (zod.to_owned(), valibot.to_owned()),
            "{schema}"
        );
    }
    let files = files(json!({
        "Card": { "type": "object", "properties": { "last4": { "type": "string" } }, "required": ["last4"] },
        "Payment": { "oneOf": [
            { "$ref": "#/components/schemas/Card", "properties": { "kind": { "type": "string", "const": "card" } }, "required": ["kind"] },
            { "type": "object", "properties": { "kind": { "type": "string", "const": "cash" } }, "required": ["kind"] },
        ] },
    }))
    .unwrap();
    assert!(
        file(&files, "zod.ts").contains("export const Payment = z.union([z.intersection(Card, z.object({ kind: z.literal(\"card\") })), z.object({ kind: z.literal(\"cash\") })])"),
        "{}",
        file(&files, "zod.ts")
    );
    for lib in [Lib::Zod, Lib::Valibot] {
        assert_eq!(
            writer_refuses(lib, json!({ "type": "object", "patternProperties": [] })),
            (
                "/schemas/S/patternProperties".to_owned(),
                "patternProperties".to_owned()
            )
        );
        assert_eq!(
            writer_refuses(
                lib,
                json!({ "type": "object", "patternProperties": { "a/~": { "not": {} } } })
            )
            .0,
            "/schemas/S/patternProperties/a~1~0/not"
        );
    }
}
