//! PL6: the generated zod and valibot schemas accept exactly the bodies the server accepts.
//!
//! This test sends a corpus of request bodies (a valid baseline and one-field variants at
//! the edges of each rule) through the fixture app and records the server's verdicts in
//! tests/ts/generated/corpus.json. differential.test.ts parses the same bodies with the
//! generated schemas and fails on any verdict that differs. `UPDATE_CONTRACT=1` rewrites
//! the corpus; otherwise a stale one fails here.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum_contract_codegen::__private::update_requested;
use serde_json::{Value, json};
use tower::ServiceExt;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/ts/generated/corpus.json"
);

/// A copy of `base` with the member at `path` set to `value`, or removed when it is `None`.
fn with(base: &Value, path: &[&str], value: Option<Value>) -> Value {
    let mut out = base.clone();
    let (last, parents) = path.split_last().expect("a non-empty path");
    let mut at = &mut out;
    for key in parents {
        at = match at {
            Value::Array(items) => &mut items[key.parse::<usize>().expect("an index")],
            other => &mut other[*key],
        };
    }
    let object = at.as_object_mut().expect("an object");
    match value {
        Some(value) => object.insert((*last).to_owned(), value),
        None => object.remove(*last),
    };
    out
}

/// E-mail addresses at the edges of garde's rule: syntax, part lengths, IP literals.
fn emails() -> Vec<Value> {
    let long = |n: usize| "a".repeat(n);
    let labels = |n: usize| vec!["b".repeat(63); n].join(".");
    [
        "no-at",
        "a@b",
        "a@",
        "@b.c",
        "a b@c.d",
        "a@b..c",
        "a.@b.c",
        "a..b@c.d",
        "ann@[127.0.0.1]",
        "ünï@example.com",
        "a@münchen.de",
        "a+tag@b.co",
        &format!("{}@b.c", long(64)),
        &format!("{}@b.c", long(65)),
        &format!("a@{}.c", "b".repeat(63)),
        &format!("a@{}.c", "b".repeat(64)),
        &format!("a@{}", labels(4)),
        &format!("a@{}", labels(5)),
        "\"a b\"@c.d",
        "a@b@c.d",
        "a@[127.0.0.1",
        "a@[127.0.0.256]",
        "a@[127.0.0.01]",
        "a@[0.0.0.0]",
        "a@[::1]",
        "a@[::]",
        "a@[1:2:3:4:5:6:7:8]",
        "a@[1:2:3:4:5:6:7:8:9]",
        "a@[1:2:3:4:5:6:7::]",
        "a@[1:2:3:4:5:6:7:8::]",
        "a@[::ffff:1.2.3.4]",
        "a@[1:2:3:4:5:6:1.2.3.4]",
        "a@[1.2.3.4::]",
        "a@[1:2:3:4:5:6:7:1.2.3.4]",
        "a@[12345::]",
        "a@[:1::]",
        "a@[1::2:]",
        "a@[::1%eth0]",
        "a@127.0.0.1",
        "a@b.c-",
        "a@-b.c",
        "a@b_c.d",
    ]
    .into_iter()
    .map(Value::from)
    .collect()
}

/// Each variant of the internally tagged `Contact`, and broken ones.
fn contacts() -> Vec<Value> {
    vec![
        json!({ "kind": "phone", "number": "1" }),
        json!({ "kind": "phone", "number": "1", "extension": null }),
        json!({ "kind": "phone", "number": "1", "extension": "2" }),
        json!({ "kind": "phone" }),
        json!({ "kind": "none" }),
        json!({ "kind": "none", "extra": 1 }),
        json!({ "kind": "fax" }),
        json!({ "kind": "email" }),
        json!({ "address": "a@b.c" }),
    ]
}

fn create_user_bodies() -> Vec<Value> {
    let base = json!({
        "displayName": "Ann",
        "email": "ann@example.com",
        "age": 30,
        "tags": [{ "name": "rust" }],
        "role": "admin",
        "labels": { "a": 1 },
        "contact": { "kind": "email", "address": "ann@example.com" },
    });
    let mut out = vec![base.clone()];
    let mut set = |path: &[&str], values: Vec<Value>| {
        out.extend(values.into_iter().map(|v| with(&base, path, Some(v))));
    };
    set(
        &["displayName"],
        vec![
            json!(""),
            json!("a"),
            json!("a".repeat(50)),
            json!("a".repeat(51)),
            json!("é".repeat(25)),
            json!("é".repeat(26)),
            json!("é".repeat(50)),
            json!("é".repeat(51)),
            json!("😀".repeat(13)),
            json!("😀".repeat(26)),
            json!("😀".repeat(50)),
            json!("😀".repeat(51)),
            json!(null),
            json!(1),
        ],
    );
    set(&["email"], emails());
    set(
        &["age"],
        vec![
            json!(0),
            json!(150),
            json!(151),
            json!(255),
            json!(256),
            json!(-1),
            json!(1.5),
            json!(null),
            json!("30"),
        ],
    );
    set(
        &["tags"],
        vec![
            json!([]),
            json!([{ "name": "" }]),
            json!([{ "name": "ABC" }]),
            json!([{ "name": "abc", "extra": 1 }]),
            json!([{}]),
            json!({}),
        ],
    );
    set(
        &["role"],
        vec![json!("member"), json!("Admin"), json!("owner"), json!(null)],
    );
    set(
        &["labels"],
        vec![
            json!({}),
            json!({ "a": -1 }),
            json!({ "a": 4_294_967_295_u64 }),
            json!({ "a": 4_294_967_296_u64 }),
            json!({ "a": 1.5 }),
            json!({ "a": null }),
        ],
    );
    set(&["contact"], contacts());
    set(&["extra"], vec![json!(1)]);
    for key in [
        "displayName",
        "email",
        "age",
        "tags",
        "role",
        "labels",
        "contact",
    ] {
        out.push(with(&base, &[key], None));
    }
    out.extend([json!(null), json!([]), json!("x")]);
    out
}

#[allow(clippy::too_many_lines)]
fn order_bodies() -> Vec<Value> {
    let item = json!({ "sku": "AB-123", "quantity": 1 });
    let base = json!({
        "items": [item],
        "budget": 10,
        "note": null,
        "codes": [],
        "express": false,
        "slots": {},
        "payment": { "kind": "cash" },
    });
    let mut out = vec![base.clone()];
    let mut set = |path: &[&str], values: Vec<Value>| {
        out.extend(values.into_iter().map(|v| with(&base, path, Some(v))));
    };
    set(
        &["items"],
        vec![
            json!([]),
            json!([item, item, item]),
            json!([item, item, item, item]),
        ],
    );
    set(
        &["items", "0", "sku"],
        ["ab-123", "AB-1234", "AB-12", "AB-123\n", "ÅB-123", ""]
            .into_iter()
            .map(Value::from)
            .collect(),
    );
    set(
        &["items", "0", "quantity"],
        vec![
            json!(0),
            json!(99),
            json!(100),
            json!(-1),
            json!(2_147_483_648_u64),
            json!(1.5),
            json!("1"),
        ],
    );
    set(
        &["budget"],
        vec![
            json!(0.5),
            json!(0.49),
            json!(1000),
            json!(1000.01),
            json!(0),
            json!(-1),
            json!("10"),
            json!(null),
        ],
    );
    set(
        &["note"],
        vec![
            json!(""),
            json!("a".repeat(10)),
            json!("a".repeat(11)),
            json!("é".repeat(10)),
            json!("😀".repeat(11)),
            json!(1),
        ],
    );
    set(
        &["codes"],
        vec![
            json!(["a", "b"]),
            json!(["a", "b", "c"]),
            json!(["a", "a"]),
            json!(["a", "a", "b"]),
            json!(["a", "b", "a", "b", "a"]),
            json!([1]),
            json!(null),
        ],
    );
    set(&["express"], vec![json!(true), json!("true"), json!(0)]);
    set(
        &["slots"],
        vec![
            json!({ "1": "a", "20": "b" }),
            json!({ "x": "a" }),
            json!({ "-1": "a" }),
            json!({ "1": 2 }),
            json!([]),
        ],
    );
    set(
        &["payment"],
        vec![
            json!({ "kind": "card", "last4": "4242" }),
            json!({ "kind": "card" }),
            json!({ "last4": "4242" }),
            json!({ "kind": "cheque" }),
            json!({ "kind": "cash", "last4": "4242" }),
        ],
    );
    set(&["extra"], vec![json!(1)]);
    for key in [
        "items", "budget", "note", "codes", "express", "slots", "payment",
    ] {
        out.push(with(&base, &[key], None));
    }
    out
}

/// Bodies at the edges of patterns written in Rust's regex syntax and of wide numbers. A body
/// is JSON text, as a JavaScript client sends it: numbers as `JSON.stringify` writes them, and
/// `LONE` stands for a lone surrogate escape (`\ud800`), which a `Value` cannot hold.
fn pattern_bodies() -> Vec<String> {
    let base = json!({
        "dot": "a",
        "ascii_ci": "ab",
        "end": "abc",
        "word": "a cat",
        "big": 1,
        "signed": -1,
        "small": 1.5,
        "keys": {},
    });
    let mut out = vec![base.to_string()];
    let mut set = |key: &str, values: Vec<Value>| {
        out.extend(
            values
                .into_iter()
                .map(|v| with(&base, &[key], Some(v)).to_string()),
        );
    };
    set(
        "dot",
        ["😀", "😀😀😀", "a\rb", "a\nb", "abcd", "", "aLONE"]
            .map(Value::from)
            .to_vec(),
    );
    set(
        "ascii_ci",
        ["AB", "aB", "ac", "ab\n"].map(Value::from).to_vec(),
    );
    set("end", ["abc\n", "ABC", "é"].map(Value::from).to_vec());
    set(
        "word",
        ["concat", "cat", "écat", "cat_", "cat!"]
            .map(Value::from)
            .to_vec(),
    );
    let numbers = |raw: &[&str]| -> Vec<Value> {
        raw.iter()
            .map(|n| serde_json::from_str(n).expect("a number"))
            .collect()
    };
    set(
        "big",
        numbers(&[
            "9007199254740994",
            "18446744073709549568",
            "18446744073709551616",
            "1e300",
            "-1",
        ]),
    );
    set(
        "signed",
        numbers(&[
            "-9007199254740994",
            "-9223372036854775808",
            "9223372036854774784",
            "9223372036854775808",
            "1.5",
        ]),
    );
    set(
        "small",
        numbers(&[
            "3.4028235677973366e38",
            "3.402823567797337e38",
            "1e39",
            "-1e39",
        ]),
    );
    set(
        "keys",
        vec![
            json!({ "0": "a", "-1": "b", "10": "c" }),
            json!({ "01": "a" }),
            json!({ "-0": "a" }),
            json!({ "-01": "a" }),
            json!({ "+1": "a" }),
            json!({ "x": "a" }),
            json!({ "LONE": "a" }),
        ],
    );
    out.into_iter()
        .map(|text| text.replace("LONE", r"\ud800"))
        .collect()
}

/// Whether the fixture app accepts `body` at `path`: its handler ran, so the status is not
/// one of the rejections (400 malformed, 422 invalid).
async fn accepts(app: &axum::Router, path: &str, body: &str) -> bool {
    let request = Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let status = app.clone().oneshot(request).await.unwrap().status();
    assert!(
        matches!(
            status,
            StatusCode::CREATED
                | StatusCode::CONFLICT
                | StatusCode::BAD_REQUEST
                | StatusCode::UNPROCESSABLE_ENTITY
        ),
        "{path} {body}: unexpected {status}"
    );
    !matches!(
        status,
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
    )
}

/// PL6: the corpus is the server's verdicts; differential.test.ts holds the schemas to them.
#[tokio::test]
async fn pl6_corpus_records_the_server_verdicts() {
    let (app, _) = common::app();
    let mut corpus = Vec::new();
    let text = |bodies: Vec<Value>| bodies.iter().map(Value::to_string).collect::<Vec<_>>();
    for (schema, path, bodies) in [
        ("CreateUser", "/users", text(create_user_bodies())),
        ("Order", "/orders", text(order_bodies())),
        ("Patterns", "/patterns", pattern_bodies()),
    ] {
        for body in bodies {
            let accept = accepts(&app, path, &body).await;
            corpus.push(json!({ "schema": schema, "body": body, "accept": accept }));
        }
    }
    // Calibration: the corpus holds verdicts both ways for each schema.
    for schema in ["CreateUser", "Order"] {
        for accept in [true, false] {
            assert!(
                corpus
                    .iter()
                    .any(|e| e["schema"] == schema && e["accept"] == accept),
                "{schema} has no {accept} verdict"
            );
        }
    }
    let contents = serde_json::to_string_pretty(&corpus).unwrap() + "\n";
    if update_requested(std::env::var("UPDATE_CONTRACT").ok().as_deref()) {
        std::fs::write(CORPUS, contents).unwrap();
    } else {
        let current = std::fs::read_to_string(CORPUS).unwrap_or_default();
        assert!(
            current == contents,
            "{CORPUS} is stale: run `UPDATE_CONTRACT=1 cargo test -p axum-contract-codegen`"
        );
    }
}
