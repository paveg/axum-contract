//! Support for the code `#[derive(Problem)]` generates. Not public API.

use axum::http::StatusCode;
use schemars::Schema;
use serde_json::{Map, Value, json};

use crate::catalog::{ProblemType, problem_type_uri};
use crate::problem::{ProblemDetails, STANDARD_MEMBERS};

pub use crate::catalog::resolve_reference;
pub use crate::contract::merge_definitions;
#[cfg(feature = "_valid")]
pub use crate::extract::client_path;
pub use crate::openapi::dropped_members;
pub use axum;
pub use schemars;

/// The problem for one variant, before its extension members are added.
#[must_use]
pub fn problem(ty: &ProblemType, detail: String) -> ProblemDetails {
    let status = StatusCode::from_u16(ty.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let problem = ProblemDetails::new(status)
        .with_type(ty.type_ref)
        .with_title(ty.title)
        .with_detail(detail);
    if ty.expose { problem.expose() } else { problem }
}

/// The schema of one variant's response body: `type`, `title` and `status` as constants, then
/// `detail`, `instance` and the extension members, except where the status masks them.
#[must_use]
pub fn variant_schema(ty: &ProblemType, extensions: Vec<(&str, Schema)>) -> Value {
    let masked = ty.status >= 500 && !ty.expose;
    let mut properties = Map::new();
    let mut required = vec![json!("type"), json!("title"), json!("status")];
    if !masked {
        for (name, schema) in extensions {
            if !STANDARD_MEMBERS.contains(&name) {
                properties.insert(name.to_owned(), schema.to_value());
                required.push(json!(name));
            }
        }
        properties.insert("detail".to_owned(), json!({ "type": "string" }));
    }
    properties.insert("instance".to_owned(), json!({ "type": "string" }));
    // A `type` next to each `const` keeps the schema readable by tools that need one (utoipa).
    let type_uri = problem_type_uri(ty.type_ref);
    properties.insert(
        "type".to_owned(),
        json!({ "type": "string", "const": type_uri }),
    );
    properties.insert(
        "title".to_owned(),
        json!({ "type": "string", "const": ty.title }),
    );
    properties.insert(
        "status".to_owned(),
        json!({ "type": "integer", "const": ty.status }),
    );
    json!({ "type": "object", "properties": properties, "required": required })
}

/// The `oneOf` over every variant's schema.
#[must_use]
pub fn one_of(variants: &[Value]) -> Schema {
    Schema::try_from(json!({ "oneOf": variants })).unwrap_or_default()
}
