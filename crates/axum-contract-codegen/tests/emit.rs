//! types.ts for hand-written contracts: every JSON Schema form the emitter reads, and every way
//! it refuses one.

use axum_contract::Contract;
use axum_contract_codegen::__private::update_requested;
use axum_contract_codegen::{CodegenError, File, Targets, check_or_write};
use serde_json::{Value, json};

fn files(contract: &Contract) -> Result<Vec<File>, CodegenError> {
    axum_contract_codegen::generate(contract, &Targets::new("").zod(true).valibot(true))
}

fn contract(value: Value) -> Contract {
    serde_json::from_value(value).unwrap()
}

/// The schema section of types.ts for one schema named `S`.
#[allow(clippy::needless_pass_by_value)] // callers pass json!(...) literals
fn emit(schema: Value) -> Result<String, CodegenError> {
    let c = contract(json!({ "operations": [], "problems": [], "schemas": { "S": schema } }));
    let types = files(&c)?.remove(1).contents;
    let start = types.find("export type S = ").unwrap() + "export type S = ".len();
    let end = types[start..].find(";\n\n").unwrap() + start;
    Ok(types[start..end].to_owned())
}

fn refused(schema: Value) -> (String, String) {
    match emit(schema).unwrap_err() {
        CodegenError::Unsupported { at, keyword } => (at, keyword),
        other => panic!("{other}"),
    }
}

/// EM1: each JSON Schema form becomes its TypeScript type.
#[test]
fn em1_forms() {
    let cases = [
        (json!(true), "unknown"),
        (json!(false), "never"),
        (json!({}), "unknown"),
        (json!({ "description": "x" }), "unknown"),
        (
            json!({ "type": "string", "minLength": 1, "format": "email" }),
            "string",
        ),
        (json!({ "type": "integer" }), "number"),
        (json!({ "type": "number" }), "number"),
        (json!({ "type": "boolean" }), "boolean"),
        (json!({ "type": "null" }), "null"),
        (json!({ "type": ["string", "null"] }), "string | null"),
        (json!({ "type": ["integer", "number"] }), "number"),
        (json!({ "const": 3 }), "3"),
        (json!({ "const": "a\"b" }), "\"a\\\"b\""),
        (
            json!({ "enum": ["a", 1, null, true] }),
            "\"a\" | 1 | null | true",
        ),
        (json!({ "enum": [] }), "never"),
        (json!({ "type": "array" }), "unknown[]"),
        (json!({ "type": "array", "items": false }), "never[]"),
        (
            json!({ "type": "array", "items": { "type": ["string", "null"] } }),
            "(string | null)[]",
        ),
        (
            json!({ "type": "array", "prefixItems": [{ "type": "string" }], "items": false }),
            "[string]",
        ),
        (
            json!({ "type": "array", "prefixItems": [{ "type": "string" }] }),
            "[string, ...unknown[]]",
        ),
        (
            json!({ "type": "array", "prefixItems": [{ "type": "string" }], "maxItems": 1 }),
            "[string]",
        ),
        (
            json!({ "type": "array", "prefixItems": [{ "type": "string" }], "maxItems": 2, "items": { "type": "null" } }),
            "[string, ...null[]]",
        ),
        (json!({ "type": "object" }), "{ [key: string]: unknown }"),
        (
            json!({ "type": "object", "additionalProperties": true }),
            "{ [key: string]: unknown }",
        ),
        (
            json!({ "type": "object", "additionalProperties": false }),
            "{ [key: string]: never }",
        ),
        (
            json!({ "type": "object", "additionalProperties": { "type": "integer" } }),
            "{ [key: string]: number }",
        ),
        (
            json!({ "anyOf": [{ "type": "string" }, { "type": "null" }] }),
            "string | null",
        ),
        (
            json!({ "oneOf": [{ "const": "a" }, { "const": "a" }] }),
            "\"a\"",
        ),
        (
            json!({ "allOf": [{ "type": ["string", "null"] }, { "const": "a" }] }),
            "(string | null) & \"a\"",
        ),
        (
            json!({ "type": "string", "oneOf": [{ "const": "a" }, { "const": "b" }] }),
            "string & (\"a\" | \"b\")",
        ),
        (
            json!({ "type": "array", "items": { "allOf": [{ "type": "string" }, { "type": "string" }] } }),
            "(string & string)[]",
        ),
    ];
    for (schema, want) in cases {
        assert_eq!(emit(schema.clone()).unwrap(), want, "{schema}");
    }
}

/// EM2: objects: optional members, quoted keys, descriptions and an index signature.
#[test]
fn em2_objects() {
    let got = emit(json!({
        "type": "object",
        "description": "ignored here",
        "properties": {
            "a": { "type": "string", "description": "one\n\ntwo */" },
            "b-c": { "type": "object", "properties": { "d": { "type": "integer" } }, "required": ["d"] },
            "e": { "type": "boolean" }
        },
        "required": ["a"],
        "additionalProperties": { "type": "integer" }
    }))
    .unwrap();
    assert_eq!(
        got,
        "{\n  /**\n   * one\n   *\n   * two *\\/\n   */\n  a: string;\n  \"b-c\"?: {\n    d: number;\n  };\n  e?: boolean;\n  [key: string]: number | string | {\n    d: number;\n  } | boolean | undefined;\n}"
    );
    let closed =
        emit(json!({ "properties": { "a": true }, "additionalProperties": false })).unwrap();
    assert_eq!(closed, "{\n  a?: unknown;\n}");
}

/// EM3: anything outside the subset is refused with its JSON Pointer, never turned into `unknown`.
#[test]
fn em3_refusals() {
    assert_eq!(
        refused(json!({ "not": {} })),
        ("/schemas/S/not".to_owned(), "not".to_owned())
    );
    assert_eq!(
        refused(json!(3)),
        (
            "/schemas/S".to_owned(),
            "a schema that is not an object".to_owned()
        )
    );
    assert_eq!(refused(json!({ "$ref": "#/$defs/X" })).0, "/schemas/S/$ref");
    assert_eq!(
        refused(json!({ "$ref": "#/components/schemas/Missing" })).0,
        "/schemas/S/$ref"
    );
    assert_eq!(refused(json!({ "$ref": 1 })).0, "/schemas/S/$ref");
    assert_eq!(
        refused(json!({ "enum": "a" })),
        ("/schemas/S/enum".to_owned(), "a non-array enum".to_owned())
    );
    assert_eq!(
        refused(json!({ "type": "decimal" })),
        ("/schemas/S/type".to_owned(), "decimal".to_owned())
    );
    assert_eq!(
        refused(json!({ "type": 1 })),
        ("/schemas/S/type".to_owned(), "type".to_owned())
    );
    assert_eq!(
        refused(json!({ "anyOf": {} })),
        ("/schemas/S/anyOf".to_owned(), "anyOf".to_owned())
    );
    assert_eq!(
        refused(json!({ "type": "array", "prefixItems": {} })).0,
        "/schemas/S/prefixItems"
    );
    assert_eq!(
        refused(json!({ "type": "array", "items": { "not": {} } })).0,
        "/schemas/S/items/not"
    );
    assert_eq!(
        refused(json!({ "type": "array", "prefixItems": [{ "not": {} }] })).0,
        "/schemas/S/prefixItems/0/not"
    );
    assert_eq!(
        refused(json!({ "oneOf": [true, { "not": {} }] })).0,
        "/schemas/S/oneOf/1/not"
    );
    assert_eq!(
        refused(json!({ "properties": { "a/~b": { "not": {} } } })).0,
        "/schemas/S/properties/a~1~0b/not"
    );
    assert_eq!(
        refused(json!({ "type": "object", "additionalProperties": { "not": {} } })).0,
        "/schemas/S/additionalProperties/not"
    );
    assert_eq!(
        refused(json!({ "properties": {}, "additionalProperties": { "not": {} } })).0,
        "/schemas/S/additionalProperties/not"
    );
    let message = emit(json!({ "not": {} })).unwrap_err().to_string();
    assert_eq!(
        message,
        "contract.json /schemas/S/not: `not` has no TypeScript form in axum-contract-codegen; change the Rust type so its schema avoids it"
    );
}

fn problem(type_uri: &str) -> Value {
    json!({ "type": type_uri, "title": "T", "status": 400, "schema": { "type": "object", "properties": { "type": { "const": type_uri } }, "required": ["type"] } })
}

/// EM4: names: problems after their `type`, collisions and unnameable types refused.
#[test]
fn em4_names() {
    let c = contract(json!({
        "operations": [{ "method": "GET", "path": "/", "problems": [] }],
        "problems": [problem("urn:example:out-of-stock")],
        "schemas": { "my schema": { "type": "string" } }
    }));
    let types = files(&c).unwrap().remove(1).contents;
    assert!(
        types.contains("export type my_schema = string;\n"),
        "{types}"
    );
    assert!(
        types.contains(
            "/** 400 T: `urn:example:out-of-stock`. */\nexport type OutOfStockProblem = {"
        ),
        "{types}"
    );
    assert!(
        types.contains("export type AnyProblem = OutOfStockProblem;\n"),
        "{types}"
    );
    assert!(
        types.contains(
            "  \"GET /\": {\n    input: {};\n    response: undefined;\n    problem: never;\n  };\n"
        ),
        "{types}"
    );

    let collide = |value: Value| match files(&contract(value)).unwrap_err() {
        CodegenError::NameCollision {
            name,
            first,
            second,
        } => (name, first, second),
        other => panic!("{other}"),
    };
    assert_eq!(
        collide(
            json!({ "operations": [], "problems": [], "schemas": { "a b": true, "a_b": true } })
        ),
        ("a_b".to_owned(), "a b".to_owned(), "a_b".to_owned())
    );
    assert_eq!(
        collide(json!({ "operations": [], "problems": [], "schemas": { "Operations": true } })),
        (
            "Operations".to_owned(),
            "axum-contract-codegen's Operations".to_owned(),
            "Operations".to_owned()
        )
    );
    let (name, first, second) = collide(json!({
        "operations": [], "schemas": { "EmailTakenProblem": true },
        "problems": [problem("https://a.example/email-taken")]
    }));
    assert_eq!(
        (name.as_str(), first.as_str(), second.as_str()),
        (
            "EmailTakenProblem",
            "EmailTakenProblem",
            "https://a.example/email-taken"
        )
    );
    let error = files(&contract(json!({
        "operations": [], "schemas": {},
        "problems": [problem("https://a.example/x"), problem("https://b.example/x")]
    })))
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "`https://a.example/x` and `https://b.example/x` both become the TypeScript type `XProblem`; rename one (`#[schemars(rename = \"...\")]` for a schema, the `type` for a problem)"
    );

    let error = files(&contract(
        json!({ "operations": [], "schemas": {}, "problems": [problem("urn:x:-")] }),
    ))
    .unwrap_err();
    assert!(matches!(&error, CodegenError::UnnamedProblem { type_uri } if type_uri == "urn:x:-"));
    assert_eq!(
        error.to_string(),
        "problem type `urn:x:-` has no word in its last segment to name a TypeScript type after"
    );
}

/// EM5: an empty contract still makes valid files, and problem schemas are checked too.
#[test]
fn em5_empty_and_problem_errors() {
    let empty = contract(json!({ "operations": [], "problems": [], "schemas": {} }));
    let types = files(&empty).unwrap().remove(1).contents;
    assert_eq!(
        types,
        "// Generated by axum-contract-codegen from contract.json. Do not edit.\n\n/** Every problem type in the contract. */\nexport type AnyProblem = never;\n\n/** Every route: its input, success body and the problems it can answer with. */\nexport type Operations = {\n};\n"
    );
    let bad = contract(
        json!({ "operations": [], "schemas": {}, "problems": [{ "type": "https://a/x", "title": "/* */", "status": 400, "schema": { "not": {} } }] }),
    );
    assert!(
        matches!(files(&bad).unwrap_err(), CodegenError::Unsupported { at, .. } if at == "/problems/0/schema/not")
    );
    let title = contract(
        json!({ "operations": [], "schemas": {}, "problems": [{ "type": "https://a/x*/", "title": "a */ b", "status": 400, "schema": true }] }),
    );
    let types = files(&title).unwrap().remove(1).contents;
    assert!(
        types
            .contains("/** 400 a *\\/ b: `https://a/x*\\/`. */\nexport type XProblem = unknown;\n"),
        "{types}"
    );
}

/// EM6: operation inputs: errors point into the operation, and unknown problem `type`s are left out.
#[test]
fn em6_operations() {
    let op = |op: Value| contract(json!({ "operations": [op], "problems": [], "schemas": {} }));
    let at = |op_value: Value| match files(&op(op_value)).unwrap_err() {
        CodegenError::Unsupported { at, .. } => at,
        other => panic!("{other}"),
    };
    assert_eq!(
        at(
            json!({ "method": "POST", "path": "/", "problems": [], "body": { "content_type": "application/json", "schema": { "not": {} } } })
        ),
        "/operations/0/body/schema/not"
    );
    assert_eq!(
        at(json!({ "method": "GET", "path": "/", "problems": [], "query": { "not": {} } })),
        "/operations/0/query/not"
    );
    assert_eq!(
        at(
            json!({ "method": "GET", "path": "/{a}", "problems": [], "path_params": { "not": {} } })
        ),
        "/operations/0/path_params/not"
    );
    assert_eq!(
        at(
            json!({ "method": "GET", "path": "/", "problems": [], "response": { "content_type": "application/json", "schema": { "not": {} } } })
        ),
        "/operations/0/response/schema/not"
    );

    let types = files(&op(json!({
        "method": "PUT", "path": "/{a-b}/{c}", "problems": ["https://unknown/x"],
        "path_params": { "type": "object", "properties": { "a-b": { "type": "integer" } } },
        "query": { "type": "object", "properties": { "q": { "type": "string" } } },
        "body": { "content_type": "text/plain", "schema": { "type": "string" } },
        "response": { "content_type": "application/json", "schema": { "type": "object", "properties": { "x": { "type": "integer" } } } }
    })))
    .unwrap()
    .remove(1)
    .contents;
    assert!(
        types.contains("  \"PUT /{a-b}/{c}\": {\n    input: {\n      body: string;\n      query: {\n        q?: string;\n      };\n      path: { \"a-b\": number; c: string };\n    };\n    response: {\n      x?: number;\n    };\n    problem: never;\n  };\n"),
        "{types}"
    );
}

/// EM7: the client's runtime table: body and response encodings, the body's content type and
/// declared problems.
#[test]
fn em7_client_table() {
    let c = contract(json!({ "operations": [
        { "method": "POST", "path": "/a", "problems": ["https://x/p", "https://x/q"],
          "body": { "content_type": "application/x-www-form-urlencoded", "schema": true },
          "response": { "content_type": "application/problem+json", "schema": true } },
        { "method": "POST", "path": "/b", "problems": [],
          "body": { "content_type": "text/csv; charset=utf-8", "schema": true },
          "response": { "content_type": "Application/JSON", "schema": true } },
        { "method": "POST", "path": "/c", "problems": [],
          "body": { "content_type": "application/octet-stream", "schema": true },
          "response": { "content_type": "image/png", "schema": true } },
        { "method": "HEAD", "path": "/d", "problems": [],
          "response": { "content_type": "application/json", "schema": true } }
    ], "problems": [], "schemas": {} }));
    let client = files(&c).unwrap().remove(2).contents;
    assert!(client.contains(concat!(
        "} = {\n",
        "  \"POST /a\": { body: \"form\", contentType: \"application/x-www-form-urlencoded\", response: \"json\", problems: [\"https://x/p\", \"https://x/q\"] },\n",
        "  \"POST /b\": { body: \"text\", contentType: \"text/csv; charset=utf-8\", response: \"json\", problems: [] },\n",
        "  \"POST /c\": { body: \"binary\", contentType: \"application/octet-stream\", response: \"binary\", problems: [] },\n",
        "  \"HEAD /d\": { body: \"none\", contentType: \"\", response: \"none\", problems: [] },\n",
        "};\n",
    )), "{client}");
    assert!(client.starts_with("// Generated by axum-contract-codegen from contract.json. Do not edit.\n\nimport type { Operations } from \"./types.js\";\n"));
    let types = files(&c).unwrap().remove(1).contents;
    assert!(types.contains("  \"POST /c\": {\n    input: {\n      body: ArrayBuffer;\n    };\n    response: ArrayBuffer;\n"), "{types}");
    assert!(
        types.contains("  \"HEAD /d\": {\n    input: {};\n    response: undefined;\n"),
        "{types}"
    );
}

/// EM11: a list or an object in a query or a form body is refused: `serde_urlencoded` reads
/// neither, so the server would reject every value.
#[test]
fn em11_urlencoded_takes_scalars_only() {
    let refused = |operation: Value, schemas: Value| match files(&contract(json!({
        "operations": [operation], "problems": [], "schemas": schemas
    })))
    .unwrap_err()
    {
        CodegenError::Unsupported { at, keyword } => (at, keyword),
        other => panic!("{other}"),
    };
    let tags = json!({ "type": "object", "properties": { "a/b": { "type": ["array", "null"], "items": { "type": "string" } } } });
    assert_eq!(
        refused(
            json!({ "method": "GET", "path": "/", "problems": [], "query": tags }),
            json!({})
        ),
        (
            "/operations/0/query/properties/a~1b".to_owned(),
            "an array in a query or form, which serde_urlencoded cannot read".to_owned()
        )
    );
    assert_eq!(
        refused(
            json!({ "method": "POST", "path": "/", "problems": [], "body": { "content_type": "application/x-www-form-urlencoded", "schema": { "$ref": "#/components/schemas/F" } } }),
            json!({ "F": { "type": "object", "properties": { "inner": { "$ref": "#/components/schemas/G" } } }, "G": { "type": "object" } })
        ),
        (
            "/operations/0/body/schema/properties/inner".to_owned(),
            "an object in a query or form, which serde_urlencoded cannot read".to_owned()
        )
    );
    // Scalars, nullable scalars and a JSON body with a list all pass.
    let ok = contract(json!({ "operations": [
        { "method": "GET", "path": "/", "problems": [], "query": { "type": "object", "properties": { "q": { "type": ["string", "null"] }, "e": { "enum": ["a"] } } } },
        { "method": "GET", "path": "/u", "problems": [], "query": { "type": "string" } },
        { "method": "POST", "path": "/", "problems": [], "body": { "content_type": "application/json", "schema": { "type": "object", "properties": { "l": { "type": "array" } } } } }
    ], "problems": [], "schemas": {} }));
    files(&ok).unwrap();
}

/// EM8: file errors carry the path; `UPDATE_CONTRACT` values.
#[test]
fn em8_io_and_update_values() {
    let dir =
        std::env::temp_dir().join(format!("axum-contract-codegen-em8-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("types.ts")).unwrap();
    let c = contract(json!({ "operations": [], "problems": [], "schemas": {} }));

    let error = check_or_write(&c, &Targets::new(&dir).update(false)).unwrap_err();
    assert!(
        matches!(&error, CodegenError::Io { path, .. } if *path == dir.join("types.ts")),
        "{error}"
    );
    assert!(std::error::Error::source(&error).is_some());
    assert!(
        error
            .to_string()
            .starts_with(&format!("{}: ", dir.join("types.ts").display()))
    );

    let error = check_or_write(&c, &Targets::new(&dir).update(true)).unwrap_err();
    assert!(
        matches!(&error, CodegenError::Io { path, .. } if *path == dir.join("types.ts")),
        "{error}"
    );

    let file = dir.join("file");
    std::fs::write(&file, "").unwrap();
    let error = check_or_write(&c, &Targets::new(file.join("sub")).update(true)).unwrap_err();
    assert!(
        matches!(&error, CodegenError::Io { path, .. } if *path == file.join("sub")),
        "{error}"
    );
    assert!(std::error::Error::source(&CodegenError::Stale { files: Vec::new() }).is_none());
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(!update_requested(None));
    assert!(!update_requested(Some("")));
    assert!(!update_requested(Some("0")));
    assert!(update_requested(Some("1")));
    assert!(update_requested(Some("yes")));
}

/// The types.ts declaration of each schema in `schemas`, by name.
#[allow(clippy::needless_pass_by_value)] // callers pass json!(...) literals
fn declarations(schemas: Value) -> Result<Vec<(String, String)>, CodegenError> {
    let c = contract(json!({ "operations": [], "problems": [], "schemas": schemas }));
    let types = files(&c)?.remove(1).contents;
    Ok(types
        .split("export type ")
        .skip(1)
        .map(|d| {
            let (name, rest) = d.split_once(" = ").unwrap();
            (
                name.to_owned(),
                rest[..rest.find(";\n\n").unwrap_or(rest.len())].to_owned(),
            )
        })
        .filter(|(name, _)| name != "AnyProblem")
        .collect())
}

/// EM9: what serde and schemars produce around tags, flattened maps, non-string keys,
/// nullable combinations and self-reference, typed as the wire has it.
#[test]
fn em9_wire_shapes() {
    let cases = [
        // An internally tagged newtype variant: the tag sits next to the `$ref`.
        (
            json!({ "$ref": "#/components/schemas/S", "properties": { "kind": { "const": "card" } }, "required": ["kind"] }),
            None,
        ),
        // A map with integer keys.
        (
            json!({ "type": "object", "patternProperties": { "^\\d+$": { "type": "string" } } }),
            Some("{ [key: string]: string }"),
        ),
        (
            json!({ "type": "object", "patternProperties": {}, "additionalProperties": false }),
            Some("{ [key: string]: never }"),
        ),
        (
            json!({ "type": "object", "patternProperties": {} }),
            Some("{ [key: string]: unknown }"),
        ),
        (
            json!({ "type": "object", "properties": { "n": { "type": "string" } }, "required": ["n"], "patternProperties": { "^\\d+$": { "type": "integer" } } }),
            Some("{\n  n: string;\n  [key: string]: number | string | undefined;\n}"),
        ),
        // A flattened map next to named fields: the index signature admits their types.
        (
            json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"], "additionalProperties": { "type": "number" } }),
            Some("{\n  name: string;\n  [key: string]: number | string | undefined;\n}"),
        ),
        // `null` stays outside the intersection with a combinator.
        (
            json!({ "type": ["object", "null"], "properties": { "a": { "type": "string" } }, "oneOf": [{ "type": "object", "properties": { "b": { "type": "string" } } }] }),
            Some("({\n  a?: string;\n} & {\n  b?: string;\n}) | null"),
        ),
        (json!({ "type": ["null"] }), Some("null")),
        (json!({ "type": ["null"], "const": null }), Some("null")),
        (
            json!({ "type": ["string", "null"], "enum": ["a", null] }),
            Some("\"a\" | null"),
        ),
    ];
    for (schema, want) in cases {
        if let Some(want) = want {
            assert_eq!(emit(schema.clone()).unwrap(), want, "{schema}");
        }
    }
    let tagged = declarations(json!({
        "Card": { "type": "object", "properties": { "last4": { "type": "string" } }, "required": ["last4"] },
        "Payment": { "oneOf": [
            { "$ref": "#/components/schemas/Card", "properties": { "kind": { "const": "card", "type": "string" } }, "required": ["kind"] },
            { "type": "object", "properties": { "kind": { "const": "cash", "type": "string" } }, "required": ["kind"] },
        ] },
    }))
    .unwrap();
    assert_eq!(
        tagged[1],
        (
            "Payment".to_owned(),
            // `&` binds tighter than `|`.
            "Card & {\n  kind: \"card\";\n} | {\n  kind: \"cash\";\n}".to_owned()
        )
    );
    // A schema named after a global type cannot hide it: types.ts refers to none.
    let record = declarations(json!({
        "Record": { "type": "object", "properties": { "tags": { "type": "object", "additionalProperties": { "type": "string" } } }, "required": ["tags"] },
    }))
    .unwrap();
    assert_eq!(record[0].1, "{\n  tags: { [key: string]: string };\n}");
    // A schema may refer to itself inside an object, array or tuple, but not be only itself.
    let nested = declarations(json!({
        "List": { "type": ["object", "null"], "properties": { "next": { "$ref": "#/components/schemas/List" } } },
        "Tree": { "type": "array", "items": { "$ref": "#/components/schemas/Tree" } },
    }))
    .unwrap();
    assert_eq!(nested[0].1, "{\n  next?: List;\n} | null");
    assert_eq!(nested[1].1, "Tree[]");
    for schema in [
        // After an object, the next reference is back at the top.
        json!({ "anyOf": [{ "type": "object" }, { "$ref": "#/components/schemas/S" }] }),
        json!({ "anyOf": [{ "$ref": "#/components/schemas/S" }, { "type": "null" }] }),
        json!({ "allOf": [{ "$ref": "#/components/schemas/S" }] }),
        json!({ "$ref": "#/components/schemas/S" }),
    ] {
        assert_eq!(
            refused(schema.clone()).1,
            "a schema that is only itself (such as `struct A(Option<Box<A>>)`)",
            "{schema}"
        );
    }
}

/// EM10: keywords for one type without that `type`, and `type` lists that are not names, are
/// refused instead of read as `unknown`.
#[test]
fn em10_untyped_keywords() {
    for keyword in [
        "items",
        "prefixItems",
        "additionalProperties",
        "patternProperties",
    ] {
        assert_eq!(
            refused(json!({ keyword: {} })),
            (
                format!("/schemas/S/{keyword}"),
                format!("`{keyword}` without `type`")
            ),
        );
    }
    assert_eq!(
        refused(json!({ "type": ["string", 7] })),
        ("/schemas/S/type".to_owned(), "type".to_owned())
    );
    assert_eq!(
        refused(json!({ "type": "object", "patternProperties": [] })),
        (
            "/schemas/S/patternProperties".to_owned(),
            "patternProperties".to_owned()
        )
    );
    assert_eq!(
        refused(json!({ "type": "object", "patternProperties": { "a/~": { "not": {} } } })).0,
        "/schemas/S/patternProperties/a~1~0/not"
    );
    // `$` and `_` are kept in a bare key.
    assert_eq!(
        emit(json!({ "properties": { "$a_b": true } })).unwrap(),
        "{\n  $a_b?: unknown;\n}"
    );
    // `properties` alone means an object, as before.
    assert_eq!(
        emit(json!({ "properties": {}, "additionalProperties": false })).unwrap(),
        "{\n}"
    );
}

/// EM12: query.ts only when asked, importing from the named adapter.
#[test]
fn em12_query_ts_imports_the_named_adapter() {
    let c = contract(json!({ "operations": [], "problems": [], "schemas": {} }));
    let names = |targets: &Targets| -> Vec<&'static str> {
        axum_contract_codegen::generate(&c, targets)
            .unwrap()
            .iter()
            .map(|f| f.name)
            .collect()
    };
    assert!(!names(&Targets::new("")).contains(&"query.ts"));
    let files = axum_contract_codegen::generate(
        &c,
        &Targets::new("").tanstack_query("@tanstack/vue-query"),
    )
    .unwrap();
    let query = files.iter().find(|f| f.name == "query.ts").unwrap();
    assert!(
        query
            .contents
            .contains(r#"queryOptions as tanstackQueryOptions } from "@tanstack/vue-query";"#),
        "{}",
        query.contents
    );
    let odd = axum_contract_codegen::generate(&c, &Targets::new("").tanstack_query("a\"b"))
        .unwrap()
        .pop()
        .unwrap();
    assert!(odd.contents.contains(r#"from "a\"b";"#), "{}", odd.contents);
}
