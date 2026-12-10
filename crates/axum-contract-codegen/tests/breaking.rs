//! Breaking-change check between two contracts (BC*).

mod common;

use axum_contract::Contract;
use axum_contract_codegen::{
    BreakingChange, CodegenError, Targets, breaking_changes, check_or_write,
};
use common::fixture;
use serde_json::{Value, json};

/// A contract with `POST /x`, whose body and response are `body` and `response` (or none for
/// `null`), and the problems listed.
fn contract(body: &Value, response: &Value, problems: &[(&str, u16)], schemas: &Value) -> Contract {
    let mut op = json!({
        "method": "POST",
        "path": "/x",
        "problems": problems.iter().map(|(t, _)| t).collect::<Vec<_>>(),
    });
    if !body.is_null() {
        op["body"] = json!({ "content_type": "application/json", "schema": body });
    }
    if !response.is_null() {
        op["response"] = json!({ "content_type": "application/json", "schema": response });
    }
    serde_json::from_value(json!({
        "operations": [op],
        "problems": problems.iter().map(|(t, s)| json!({
            "type": t,
            "title": t,
            "status": s,
            "schema": { "type": "object", "properties": { "type": { "const": t } } },
        })).collect::<Vec<_>>(),
        "schemas": schemas,
    }))
    .unwrap()
}

fn input(old: &Value, new: &Value) -> Vec<String> {
    let none = json!({});
    changes(
        &contract(old, &Value::Null, &[], &none),
        &contract(new, &Value::Null, &[], &none),
    )
}

fn output(old: &Value, new: &Value) -> Vec<String> {
    let none = json!({});
    changes(
        &contract(&Value::Null, old, &[], &none),
        &contract(&Value::Null, new, &[], &none),
    )
}

fn changes(old: &Contract, new: &Contract) -> Vec<String> {
    breaking_changes(old, new)
        .iter()
        .map(BreakingChange::to_string)
        .collect()
}

fn object(properties: &Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required })
}

#[test]
fn bc1_a_contract_does_not_break_itself() {
    let contract = fixture();
    assert_eq!(breaking_changes(&contract, &contract), Vec::new());
}

#[test]
fn bc2_inputs_must_accept_what_they_accepted() {
    let s = |extra: Value| {
        let mut schema = json!({ "type": "string" });
        schema
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        object(&json!({ "a": schema }), &["a"])
    };
    // Looser is fine.
    assert_eq!(
        input(&s(json!({ "maxLength": 5 })), &s(json!({ "maxLength": 9 }))),
        Vec::<String>::new()
    );
    assert_eq!(
        input(&s(json!({ "minLength": 3 })), &s(json!({}))),
        Vec::<String>::new()
    );
    assert_eq!(
        input(
            &object(&json!({ "a": { "type": "integer" } }), &["a"]),
            &object(&json!({ "a": { "type": "number" } }), &[])
        ),
        Vec::<String>::new()
    );
    // Tighter is not.
    assert_eq!(
        input(&s(json!({ "maxLength": 9 })), &s(json!({ "maxLength": 5 }))),
        ["POST /x body.a: the server now accepts less: `maxLength` 9 became 5"]
    );
    assert_eq!(
        input(&s(json!({})), &s(json!({ "minLength": 1 }))),
        ["POST /x body.a: the server now accepts less: `minLength` none became 1"]
    );
    assert_eq!(
        input(&s(json!({})), &s(json!({ "pattern": "^a" }))),
        ["POST /x body.a: the server now accepts less: `pattern` changed from none to \"^a\""]
    );
    assert_eq!(
        input(
            &s(json!({ "enum": ["a", "b"] })),
            &s(json!({ "enum": ["a"] }))
        ),
        ["POST /x body.a: the server now accepts less: \"b\" no longer listed"]
    );
    assert_eq!(
        input(
            &object(&json!({ "a": { "type": "number" } }), &[]),
            &object(&json!({ "a": { "type": "integer" } }), &[])
        ),
        ["POST /x body.a: the server now accepts less: type number became integer"]
    );
    assert_eq!(
        input(
            &object(&json!({}), &[]),
            &object(&json!({ "b": { "type": "string" } }), &["b"])
        ),
        ["POST /x body.b: a new required member"]
    );
    assert_eq!(
        input(
            &object(&json!({ "a": { "type": "string" } }), &[]),
            &json!({ "type": "object", "properties": {}, "additionalProperties": false })
        ),
        [
            "POST /x body.a: no longer accepted",
            "POST /x body: members the schema does not list are now refused",
        ]
    );
    assert_eq!(
        input(
            &object(&json!({}), &[]),
            &json!({ "type": "object", "additionalProperties": false })
        ),
        ["POST /x body: members the schema does not list are now refused"]
    );
    assert_eq!(
        input(&Value::Null, &object(&json!({}), &[])),
        ["POST /x body: a body is now required"]
    );
}

#[test]
fn bc3_ranges_compare_with_their_exclusivity() {
    let n = |range: Value| {
        let mut schema = json!({ "type": "number" });
        schema
            .as_object_mut()
            .unwrap()
            .extend(range.as_object().unwrap().clone());
        object(&json!({ "n": schema }), &[])
    };
    let none: Vec<String> = Vec::new();
    assert_eq!(
        input(&n(json!({ "minimum": 1 })), &n(json!({ "minimum": 0 }))),
        none
    );
    assert_eq!(
        input(
            &n(json!({ "minimum": 1 })),
            &n(json!({ "exclusiveMinimum": 0 }))
        ),
        none
    );
    assert_eq!(
        input(
            &n(json!({ "exclusiveMaximum": 5 })),
            &n(json!({ "maximum": 5 }))
        ),
        none
    );
    assert_eq!(
        input(
            &n(json!({ "exclusiveMinimum": 1 })),
            &n(json!({ "exclusiveMinimum": 1 }))
        ),
        none
    );
    assert_eq!(
        input(
            &n(json!({ "minimum": 1 })),
            &n(json!({ "exclusiveMinimum": 1 }))
        ),
        ["POST /x body.n: the server now accepts less: range >= 1 became > 1"]
    );
    assert_eq!(
        input(&n(json!({ "maximum": 5 })), &n(json!({ "maximum": 4 }))),
        ["POST /x body.n: the server now accepts less: range <= 5 became <= 4"]
    );
    assert_eq!(
        input(
            &n(json!({})),
            &n(json!({ "maximum": 4, "exclusiveMaximum": 3 }))
        ),
        ["POST /x body.n: the server now accepts less: range none became < 3"]
    );
    assert_eq!(
        input(
            &n(json!({ "minimum": 2, "exclusiveMinimum": 1 })),
            &n(json!({ "minimum": 3 }))
        ),
        ["POST /x body.n: the server now accepts less: range >= 2 became >= 3"]
    );
}

#[test]
fn bc4_responses_must_send_only_what_they_sent() {
    let none: Vec<String> = Vec::new();
    let id = object(&json!({ "id": { "type": "integer" } }), &["id"]);
    // A new optional member and a tighter rule are fine for a client.
    assert_eq!(
        output(
            &id,
            &object(
                &json!({ "id": { "type": "integer", "minimum": 1 }, "x": { "type": "string" } }),
                &["id"]
            )
        ),
        none
    );
    assert_eq!(
        output(&id, &object(&json!({ "id": { "type": "integer" } }), &[])),
        ["POST /x response.id: no longer always sent"]
    );
    assert_eq!(
        output(
            &id,
            &object(&json!({ "id": { "type": ["integer", "null"] } }), &["id"])
        ),
        ["POST /x response.id: the server can now send more: type integer became integer | null"]
    );
    assert_eq!(
        output(
            &object(&json!({ "s": { "enum": ["a"] } }), &["s"]),
            &object(&json!({ "s": { "enum": ["a", "b"] } }), &["s"])
        ),
        ["POST /x response.s: the server can now send more: \"b\" newly listed"]
    );
    assert_eq!(
        output(
            &object(
                &json!({ "s": { "type": "array", "items": { "type": "string" }, "uniqueItems": true } }),
                &[]
            ),
            &object(
                &json!({ "s": { "type": "array", "items": { "type": "string" } } }),
                &[]
            )
        ),
        ["POST /x response.s: the server can now send more: items may now repeat"]
    );
    assert_eq!(
        output(
            &object(
                &json!({ "s": { "type": "array", "items": { "type": "integer" } } }),
                &[]
            ),
            &object(
                &json!({ "s": { "type": "array", "items": { "type": "string" } } }),
                &[]
            )
        ),
        ["POST /x response.s[]: the server can now send more: type integer became string"]
    );
    assert_eq!(
        output(&id, &Value::Null),
        ["POST /x response: the success body was removed"]
    );
    assert_eq!(output(&Value::Null, &id), none);
}

#[test]
fn bc5_choices_and_references_compare_branch_by_branch() {
    let schemas = json!({
        "Card": object(&json!({ "kind": { "const": "card" } }), &["kind"]),
        "Cash": object(&json!({ "kind": { "const": "cash" } }), &["kind"]),
        "Node": object(&json!({ "next": { "anyOf": [{ "$ref": "#/components/schemas/Node" }, { "type": "null" }] } }), &[]),
    });
    let r = |name: &str| json!({ "$ref": format!("#/components/schemas/{name}") });
    let one_of =
        |names: &[&str]| json!({ "oneOf": names.iter().map(|n| r(n)).collect::<Vec<_>>() });
    let c = |body: &Value, response: &Value| contract(body, response, &[], &schemas);
    let none: Vec<String> = Vec::new();
    // A recursive schema compares with itself.
    assert_eq!(
        changes(&c(&r("Node"), &r("Node")), &c(&r("Node"), &r("Node"))),
        none
    );
    // Accepting a new choice is fine; dropping one is not.
    assert_eq!(
        changes(
            &c(&one_of(&["Card"]), &Value::Null),
            &c(&one_of(&["Card", "Cash"]), &Value::Null)
        ),
        none
    );
    assert_eq!(
        changes(
            &c(&one_of(&["Card", "Cash"]), &Value::Null),
            &c(&one_of(&["Card"]), &Value::Null)
        ),
        [
            "POST /x body: a choice the server accepted is no longer accepted: {\"$ref\":\"#/components/schemas/Cash\"}"
        ]
    );
    // Sending a new choice breaks a client's exhaustive switch.
    assert_eq!(
        changes(
            &c(&Value::Null, &one_of(&["Card"])),
            &c(&Value::Null, &one_of(&["Card", "Cash"]))
        ),
        [
            "POST /x response: the server can send a choice the old schema did not list: {\"$ref\":\"#/components/schemas/Cash\"}"
        ]
    );
    assert_eq!(
        changes(
            &c(&r("Missing"), &Value::Null),
            &c(&r("Card"), &Value::Null)
        ),
        ["POST /x body: a schema reference does not resolve"]
    );
}

#[test]
fn bc6_operations_and_problem_types() {
    let none = json!({});
    let empty = json!({});
    let old = contract(&Value::Null, &Value::Null, &[("a", 400), ("b", 404)], &none);
    let fewer = contract(&Value::Null, &Value::Null, &[("a", 400)], &none);
    let more = contract(
        &Value::Null,
        &Value::Null,
        &[("a", 400), ("b", 404), ("c", 409)],
        &none,
    );
    let moved = contract(&Value::Null, &Value::Null, &[("a", 422), ("b", 404)], &none);
    assert_eq!(changes(&old, &fewer), Vec::<String>::new());
    assert_eq!(
        changes(&old, &more),
        ["POST /x problem c: the operation can now answer with this problem type"]
    );
    assert_eq!(
        changes(&old, &moved),
        ["POST /x problem a: the status changed from 400 to 422"]
    );
    let gone: Contract =
        serde_json::from_value(json!({ "operations": [], "problems": [], "schemas": empty }))
            .unwrap();
    assert_eq!(changes(&old, &gone), ["POST /x: the operation was removed"]);
    // A new operation breaks no one.
    assert_eq!(changes(&gone, &old), Vec::<String>::new());
}

#[test]
fn bc7_unknown_keywords_and_media_types() {
    let with = |extra: Value| object(&json!({ "a": { "type": "string", "x-rule": extra } }), &[]);
    assert_eq!(
        input(&with(json!(1)), &with(json!(1))),
        Vec::<String>::new()
    );
    assert_eq!(
        input(&with(json!(1)), &with(json!(2))),
        ["POST /x body.a: `x-rule` changed, which this check cannot compare"]
    );
    let none = json!({});
    let mut form = contract(&json!({ "type": "object" }), &Value::Null, &[], &none);
    form.operations[0].body.as_mut().unwrap().content_type =
        "application/x-www-form-urlencoded".to_owned();
    assert_eq!(
        changes(
            &contract(&json!({ "type": "object" }), &Value::Null, &[], &none),
            &form
        ),
        [
            "POST /x body: the media type changed from application/json to application/x-www-form-urlencoded"
        ]
    );
}

#[test]
fn bc8_check_or_write_refuses_a_breaking_rewrite_unless_allowed() {
    let dir =
        std::env::temp_dir().join(format!("axum-contract-codegen-bc8-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let none = json!({});
    let old = contract(&Value::Null, &Value::Null, &[("a", 400)], &none);
    let new = contract(&Value::Null, &Value::Null, &[("a", 400), ("c", 409)], &none);
    let targets = Targets::new(&dir).update(true).allow_breaking(false);
    // No base yet: the first write passes.
    check_or_write(&old, &targets).unwrap();
    let error = check_or_write(&new, &targets).unwrap_err();
    let CodegenError::Breaking { changes, .. } = &error else {
        panic!("{error}")
    };
    assert_eq!(changes.len(), 1);
    assert!(
        error.to_string().contains("set ALLOW_BREAKING=1"),
        "{error}"
    );
    assert!(
        error.to_string().ends_with(
            "- POST /x problem c: the operation can now answer with this problem type\n"
        ),
        "{error}"
    );
    check_or_write(&new, &targets.clone().allow_breaking(true)).unwrap();

    // A base given explicitly applies to checking too; an empty or missing one is skipped.
    let base = dir.join("base.json");
    std::fs::write(&base, serde_json::to_string(&new).unwrap()).unwrap();
    let check = Targets::new(&dir)
        .update(false)
        .allow_breaking(false)
        .base(&base);
    check_or_write(&new, &check).unwrap();
    assert!(matches!(
        check_or_write(&old, &check),
        Err(CodegenError::Stale { .. })
    ));
    std::fs::write(&base, serde_json::to_string(&more_problems()).unwrap()).unwrap();
    assert!(matches!(
        check_or_write(&new, &check),
        Err(CodegenError::Breaking { .. })
    ));
    std::fs::write(&base, "").unwrap();
    check_or_write(&new, &check).unwrap();
    std::fs::remove_file(&base).unwrap();
    check_or_write(&new, &check).unwrap();
    std::fs::write(&base, "{").unwrap();
    let error = check_or_write(&new, &check).unwrap_err();
    assert!(matches!(error, CodegenError::InvalidBase { .. }), "{error}");
    assert!(
        error.to_string().contains("is not a contract.json"),
        "{error}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A base with an operation the current contract no longer has.
fn more_problems() -> Contract {
    let none = json!({});
    let mut base = contract(&Value::Null, &Value::Null, &[("a", 400), ("c", 409)], &none);
    let mut extra = base.operations[0].clone();
    "/y".clone_into(&mut extra.path);
    base.operations.push(extra);
    base
}

#[test]
fn bc9_tuples_extra_members_and_whole_numbers() {
    let tuple = |items: Value| json!({ "type": "array", "prefixItems": items });
    assert_eq!(
        input(
            &tuple(json!([{ "type": "integer" }, { "type": "string" }])),
            &tuple(json!([{ "type": "integer" }, { "type": "integer" }]))
        ),
        ["POST /x body[1]: the server now accepts less: type string became integer"]
    );
    assert_eq!(
        input(
            &tuple(json!([{ "type": "integer" }])),
            &tuple(json!([{ "type": "integer" }, { "type": "integer" }]))
        ),
        ["POST /x body: the tuple's length changed"]
    );
    assert_eq!(
        input(
            &tuple(json!([{ "type": "integer" }])),
            &json!({ "type": "array" })
        ),
        ["POST /x body: the tuple's length changed"]
    );
    // A member the new schema does not list is held to its additionalProperties.
    let open =
        |extra: Value| json!({ "type": "object", "properties": {}, "additionalProperties": extra });
    assert_eq!(
        input(
            &object(&json!({ "a": { "type": "string" } }), &[]),
            &open(json!({ "type": "integer" }))
        ),
        [
            "POST /x body.a: the server now accepts less: type string became integer",
            // Other unlisted members, which the old schema took whatever they held.
            "POST /x body: `additionalProperties` changed",
        ]
    );
    assert_eq!(
        input(
            &object(&json!({ "a": { "type": "string" } }), &[]),
            &open(json!(true))
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        input(
            &open(json!({ "type": "number" })),
            &open(json!({ "type": "integer" }))
        ),
        ["POST /x body.*: the server now accepts less: type number became integer"]
    );
    assert_eq!(
        input(&open(json!(true)), &open(json!({ "type": "string" }))),
        ["POST /x body: `additionalProperties` changed"]
    );
    // An integer fits a number, and nothing else.
    assert_eq!(
        input(
            &object(&json!({ "a": { "type": "integer" } }), &[]),
            &object(&json!({ "a": { "type": "string" } }), &[])
        ),
        ["POST /x body.a: the server now accepts less: type integer became string"]
    );
}

/// BC10: members beside a `oneOf` (a flattened enum next to named fields), a list that became a
/// set under the same `minItems`, and a member newly named beside a flattened map.
#[test]
fn bc10_members_beside_choices_sets_and_flattened_maps() {
    let choices = json!([
        { "type": "object", "properties": { "kind": { "const": "cash" } }, "required": ["kind"] },
        { "type": "object", "properties": { "kind": { "const": "card" } }, "required": ["kind"] },
    ]);
    let flat = json!({ "type": "object", "oneOf": choices });
    let with_customer = json!({
        "type": "object",
        "oneOf": choices,
        "properties": { "customer": { "type": "string" } },
        "required": ["customer"],
    });
    assert_eq!(
        input(&flat, &with_customer),
        ["POST /x body.customer: a new required member"]
    );
    assert_eq!(
        output(&with_customer, &flat),
        ["POST /x response.customer: no longer always sent"]
    );
    let optional = json!({
        "type": "object",
        "oneOf": choices,
        "properties": { "customer": { "type": "string" } },
    });
    assert_eq!(input(&flat, &optional), Vec::<String>::new());
    assert_eq!(input(&with_customer, &with_customer), Vec::<String>::new());

    let list = json!({ "type": "array", "items": { "type": "string" }, "minItems": 2 });
    let set = json!({ "type": "array", "items": { "type": "string" }, "minItems": 2, "uniqueItems": true });
    assert_eq!(
        input(&list, &set),
        ["POST /x body: the server now accepts less: `minItems` now counts distinct items"]
    );
    let one = json!({ "type": "array", "items": { "type": "string" }, "minItems": 1 });
    let one_set = json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "uniqueItems": true });
    assert_eq!(input(&one, &one_set), Vec::<String>::new());

    let map = json!({ "type": "object", "additionalProperties": { "type": "string" } });
    let typed = json!({
        "type": "object",
        "properties": { "level": { "type": ["integer", "null"] } },
        "additionalProperties": { "type": "string" },
    });
    assert_eq!(
        input(&map, &typed),
        ["POST /x body.level: the server now accepts less: type string became integer | null"]
    );
    let same = json!({
        "type": "object",
        "properties": { "level": { "type": "string" } },
        "additionalProperties": { "type": "string" },
    });
    assert_eq!(input(&map, &same), Vec::<String>::new());
}
