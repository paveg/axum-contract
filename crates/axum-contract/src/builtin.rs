use std::fmt::Write as _;

use schemars::JsonSchema;
use serde::Serialize;

use crate::Problem;

/// What `Valid<Json<_>>` and `Valid<Form<_>>` can answer with.
#[cfg(any(feature = "garde", feature = "validator"))]
pub(crate) const BODY_PROBLEMS: &[&str] = &[
    "validation-failed",
    "malformed-request",
    "unsupported-media-type",
    "payload-too-large",
];
/// What `Valid<Query<_>>` can answer with.
#[cfg(any(feature = "garde", feature = "validator"))]
pub(crate) const QUERY_PROBLEMS: &[&str] = &["validation-failed"];
/// What `Valid<Path<_>>` can answer with.
#[cfg(any(feature = "garde", feature = "validator"))]
pub(crate) const PATH_PROBLEMS: &[&str] = &["validation-failed", "server-misconfigured"];

/// The problem types `Valid` responds with when a request does not reach the handler.
#[derive(Debug, Problem)]
pub enum BuiltIn {
    /// A value was parsed but has the wrong type, misses a field or breaks a validation rule.
    #[problem(
        type = "validation-failed",
        status = 422,
        title = "Request validation failed"
    )]
    ValidationFailed {
        /// One entry per failed rule or field.
        errors: Vec<FieldError>,
    },
    /// The body is not well-formed (JSON syntax error, invalid form encoding, unreadable body).
    #[problem(type = "malformed-request", status = 400, title = "Malformed request")]
    MalformedRequest {
        /// Sent as `detail`.
        #[problem(skip)]
        message: String,
    },
    /// The `Content-Type` is missing or not the one the extractor reads.
    #[problem(
        type = "unsupported-media-type",
        status = 415,
        title = "Unsupported media type"
    )]
    UnsupportedMediaType {
        /// The media type the extractor reads.
        #[problem(skip)]
        expected: &'static str,
    },
    /// The body is larger than the configured limit.
    #[problem(type = "payload-too-large", status = 413, title = "Payload too large")]
    PayloadTooLarge,
    /// The extractor cannot work on this route, such as `Path<T>` without path parameters. A
    /// bug in the application, so the detail is masked.
    #[problem(
        type = "server-misconfigured",
        status = 500,
        title = "Server misconfigured"
    )]
    ServerMisconfigured {
        /// Logged with the `tracing` feature, never sent.
        #[problem(skip)]
        message: String,
    },
}

impl std::fmt::Display for BuiltIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ValidationFailed { errors } => {
                write!(f, "{} field(s) failed validation", errors.len())
            }
            Self::MalformedRequest { message } | Self::ServerMisconfigured { message } => {
                f.write_str(message)
            }
            Self::UnsupportedMediaType { expected } => {
                write!(f, "expected a request with Content-Type: {expected}")
            }
            Self::PayloadTooLarge => f.write_str("the request body is too large"),
        }
    }
}

impl std::error::Error for BuiltIn {}

/// One entry of the `errors` member of a `validation-failed` problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    /// Where the error is: sent as `pointer` or `parameter`, or as neither for the whole query,
    /// form or path.
    pub location: Location,
    /// The rule that failed, such as `length` (validator only; garde reports no code).
    pub code: Option<String>,
    /// A human-readable explanation.
    pub detail: String,
}

/// The wire form of [`FieldError`]: plain optional members, which every schema tool keeps.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "FieldError")]
/// One entry of the `errors` member of a `validation-failed` problem.
struct Wire<'a> {
    /// A JSON Pointer into the body as a URI fragment, such as `#/items/0/name` (RFC 9457 §3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pointer: Option<&'a str>,
    /// The name of a query, form or path parameter.
    #[serde(skip_serializing_if = "Option::is_none")]
    parameter: Option<&'a str>,
    /// The rule that failed, such as `length` (validator only).
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'a str>,
    /// A human-readable explanation.
    detail: &'a str,
}

impl Serialize for FieldError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (pointer, parameter) = match &self.location {
            Location::Pointer(pointer) => (Some(pointer.as_str()), None),
            Location::Parameter(name) => (None, Some(name.as_str())),
            Location::Parameters => (None, None),
        };
        Wire {
            pointer,
            parameter,
            code: self.code.as_deref(),
            detail: &self.detail,
        }
        .serialize(serializer)
    }
}

impl JsonSchema for FieldError {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        Wire::schema_name()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        Wire::json_schema(generator)
    }
}

/// Where a [`FieldError`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// A JSON Pointer into the body as a URI fragment, such as `#/items/0/name` (RFC 9457 §3).
    Pointer(String),
    /// The name of a query, form or path parameter.
    Parameter(String),
    /// The query, form or path as a whole, such as a struct-level rule over several parameters.
    Parameters,
}

impl Location {
    /// The location under `self` at `key` (a field name or an array index).
    #[must_use]
    pub fn join(&self, key: &str) -> Self {
        match self {
            Self::Pointer(pointer) => Self::Pointer(format!("{pointer}/{}", pointer_token(key))),
            Self::Parameters => Self::Parameter(key.to_owned()),
            Self::Parameter(name) => Self::Parameter(format!("{name}.{key}")),
        }
    }
}

/// One reference token of a JSON Pointer in a URI fragment: `~` becomes `~0` and `/` becomes
/// `~1` (RFC 6901 §3), then every byte a fragment may not hold is percent-encoded (§6).
fn pointer_token(key: &str) -> String {
    let escaped = key.replace('~', "~0").replace('/', "~1");
    let mut token = String::with_capacity(escaped.len());
    for byte in escaped.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@?".contains(&byte) {
            token.push(char::from(byte));
        } else {
            let _ = write!(token, "%{byte:02X}");
        }
    }
    token
}
