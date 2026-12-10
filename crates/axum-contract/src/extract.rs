//! Reading `Json`, `Query`, `Form` and `Path` values with every failure turned into a
//! [`BuiltIn`] problem. Shared by the garde and validator extractors.

use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, PathRejection};
use axum::extract::{FromRequest, FromRequestParts, Path, RawPathParams, Request};
use axum::http::request::Parts;
use axum::http::{Method, header};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Map, Value};

use crate::builtin::{BuiltIn, FieldError, Location};
use crate::shape::Structs;

pub(crate) const JSON: &str = "application/json";
pub(crate) const FORM: &str = "application/x-www-form-urlencoded";

/// A rule a validated value broke, at a path of Rust field names and indexes.
pub(crate) struct RuleError {
    pub(crate) path: Vec<String>,
    pub(crate) code: Option<String>,
    pub(crate) detail: String,
}

/// What a value was read from, kept to name the client's keys when validation fails.
pub(crate) enum Source {
    Json(Bytes),
    /// A query string or form body.
    Pairs(Bytes),
    /// The route's path parameter names.
    Path(Vec<String>),
}

impl Source {
    fn root(&self) -> Location {
        match self {
            Self::Json(_) => Location::Pointer("#".to_owned()),
            Self::Pairs(_) | Self::Path(_) => Location::Parameters,
        }
    }

    /// The keys the client sent, as a JSON tree.
    fn input(&self) -> Value {
        match self {
            Self::Json(bytes) => serde_json::from_slice(bytes).unwrap_or(Value::Null),
            Self::Pairs(bytes) => {
                keys(form_urlencoded::parse(bytes).map(|(key, _)| key.into_owned()))
            }
            Self::Path(names) => keys(names.iter().cloned()),
        }
    }
}

fn keys(names: impl Iterator<Item = String>) -> Value {
    Value::Object(names.map(|name| (name, Value::Null)).collect::<Map<_, _>>())
}

/// The `validation-failed` problem for `errors`, each located in the request as the client
/// wrote it (see [`client_path`]).
pub(crate) fn rule_errors<T: DeserializeOwned>(source: &Source, errors: Vec<RuleError>) -> BuiltIn {
    let input = source.input();
    let structs = match source {
        Source::Json(_) => crate::shape::structs::<T>(&input),
        Source::Pairs(_) | Source::Path(_) => Structs::new(),
    };
    let errors = errors
        .into_iter()
        .map(|error| {
            let path = client_path_in(&error.path, &input, &structs);
            let location = match (source, path.as_slice(), &input) {
                // A rule on a whole `Path<T>` value names the route's only parameter.
                (Source::Path(_), [], Value::Object(names)) if names.len() == 1 => {
                    Location::Parameters.join(names.keys().next().map_or("", String::as_str))
                }
                _ => path.iter().fold(source.root(), |at, key| at.join(key)),
            };
            FieldError {
                location,
                code: error.code,
                detail: error.detail,
            }
        })
        .collect();
    BuiltIn::ValidationFailed { errors }
}

/// Maps a path of Rust field names onto the keys in `input`: a field missing from an object is
/// matched by a key that differs only in case, `_` and `-` (`#[serde(rename_all)]`), or skipped
/// when the next field is found at the same level (`#[serde(flatten)]`). Once a key matches
/// nothing, the rest of the path is kept as written.
#[must_use]
pub fn client_path(path: &[String], input: &Value) -> Vec<String> {
    client_path_in(path, input, &Structs::new())
}

/// [`client_path`], knowing the keys of the plain structs in `input` (see [`shape`]). In a plain
/// struct no field is flattened, so a field it cannot find is the one of its keys (`#[serde(rename
/// = ...)]`) under which the rest of the path is found, when only one is.
///
/// [`shape`]: crate::shape
pub(crate) fn client_path_in(path: &[String], input: &Value, structs: &Structs) -> Vec<String> {
    let mut at = input;
    let mut out = Vec::with_capacity(path.len());
    for (index, key) in path.iter().enumerate() {
        if let Some((found, value)) = child(at, key) {
            out.push(found.to_owned());
            at = value;
            continue;
        }
        let rest = &path[index + 1..];
        let renamed = structs.get(&out).and_then(|fields| {
            let mut under = fields.iter().filter_map(|field| {
                let value = at.get(*field)?;
                let mut inner = value;
                rest.iter()
                    .all(|key| child(inner, key).map(|(_, v)| inner = v).is_some())
                    .then_some((*field, value))
            });
            match (under.next(), under.next()) {
                (Some(found), None) => Some(found),
                _ => None,
            }
        });
        if let Some((found, value)) = renamed {
            out.push(found.to_owned());
            at = value;
        } else if structs.contains_key(&out)
            || rest.first().is_none_or(|next| child(at, next).is_none())
        {
            out.extend(path[index..].iter().cloned());
            return out;
        }
    }
    out
}

/// The member of an object or the item of an array that `key` names, with the key as sent.
fn child<'a>(at: &'a Value, key: &'a str) -> Option<(&'a str, &'a Value)> {
    match at {
        Value::Object(map) => find_key(map, key),
        Value::Array(items) => key
            .parse()
            .ok()
            .and_then(|i: usize| items.get(i))
            .map(|v| (key, v)),
        _ => None,
    }
}

fn find_key<'a>(map: &'a Map<String, Value>, key: &str) -> Option<(&'a str, &'a Value)> {
    if let Some((found, value)) = map.get_key_value(key) {
        return Some((found, value));
    }
    let mut matches = map.iter().filter(|(name, _)| same_name(name, key));
    match (matches.next(), matches.next()) {
        (Some((found, value)), None) => Some((found, value)),
        _ => None,
    }
}

/// Names equal up to case, `_` and `-`: `user_name`, `userName`, `UserName`, `user-name`.
fn same_name(a: &str, b: &str) -> bool {
    let fold = |s: &str| {
        s.chars()
            .filter(|c| !matches!(c, '_' | '-'))
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    fold(a) == fold(b)
}

pub(crate) async fn json<T: DeserializeOwned, S: Send + Sync>(
    req: Request,
    state: &S,
) -> Result<(T, Source), BuiltIn> {
    if !has_content_type(&req, is_json) {
        return Err(BuiltIn::UnsupportedMediaType { expected: JSON });
    }
    let bytes = read_body(req, state).await?;
    let mut deserializer = serde_json::Deserializer::from_slice(&bytes);
    let value = serde_path_to_error::deserialize(&mut deserializer).map_err(|error| {
        let location = path_location(Location::Pointer("#".to_owned()), error.path());
        let inner = error.into_inner();
        // serde_json reports some values `T` cannot hold (a number out of range, a map key that
        // is not a number, a tuple too long) as syntax errors. In well-formed JSON they are
        // still the value's fault.
        if inner.is_data() || serde_json::from_slice::<IgnoredAny>(&bytes).is_ok() {
            invalid(location, &inner.to_string())
        } else {
            BuiltIn::MalformedRequest {
                message: inner.to_string(),
            }
        }
    })?;
    deserializer
        .end()
        .map_err(|error| BuiltIn::MalformedRequest {
            message: error.to_string(),
        })?;
    Ok((value, Source::Json(bytes)))
}

pub(crate) fn query<T: DeserializeOwned>(parts: &Parts) -> Result<(T, Source), BuiltIn> {
    urlencoded(Bytes::copy_from_slice(
        parts.uri.query().unwrap_or_default().as_bytes(),
    ))
}

pub(crate) async fn form<T: DeserializeOwned, S: Send + Sync>(
    req: Request,
    state: &S,
) -> Result<(T, Source), BuiltIn> {
    if req.method() == Method::GET || req.method() == Method::HEAD {
        return urlencoded(Bytes::copy_from_slice(
            req.uri().query().unwrap_or_default().as_bytes(),
        ));
    }
    if !has_content_type(&req, |mime| mime == FORM) {
        return Err(BuiltIn::UnsupportedMediaType { expected: FORM });
    }
    urlencoded(read_body(req, state).await?)
}

pub(crate) async fn path<T: DeserializeOwned + Send, S: Send + Sync>(
    parts: &mut Parts,
    state: &S,
) -> Result<(T, Source), BuiltIn> {
    use axum::extract::path::ErrorKind;
    let names: Vec<String> = match RawPathParams::from_request_parts(parts, state).await {
        Ok(params) => params.iter().map(|(name, _)| name.to_owned()).collect(),
        Err(_) => Vec::new(),
    };
    // A failure without a key, such as `Path<u32>` failing to parse, is at the only parameter.
    let whole = match names.as_slice() {
        [name] => Location::Parameters.join(name),
        _ => Location::Parameters,
    };
    match Path::<T>::from_request_parts(parts, state).await {
        Ok(Path(value)) => Ok((value, Source::Path(names))),
        Err(PathRejection::FailedToDeserializePathParams(error)) => {
            if error.status().is_server_error() {
                return Err(BuiltIn::ServerMisconfigured {
                    message: error.body_text(),
                });
            }
            let detail = error.body_text();
            let location = match error.kind() {
                ErrorKind::ParseErrorAtKey { key, .. }
                | ErrorKind::InvalidUtf8InPathParam { key }
                | ErrorKind::DeserializeError { key, .. } => Location::Parameters.join(key),
                ErrorKind::ParseErrorAtIndex { index, .. } => {
                    Location::Parameters.join(&index.to_string())
                }
                _ => whole,
            };
            Err(invalid(location, &detail))
        }
        Err(rejection) => Err(BuiltIn::ServerMisconfigured {
            message: rejection.body_text(),
        }),
    }
}

fn urlencoded<T: DeserializeOwned>(input: Bytes) -> Result<(T, Source), BuiltIn> {
    let deserializer = serde_urlencoded::Deserializer::new(form_urlencoded::parse(&input));
    match serde_path_to_error::deserialize(deserializer) {
        Ok(value) => Ok((value, Source::Pairs(input))),
        Err(error) => {
            let location = path_location(Location::Parameters, error.path());
            Err(invalid(location, &error.into_inner().to_string()))
        }
    }
}

async fn read_body<S: Send + Sync>(req: Request, state: &S) -> Result<Bytes, BuiltIn> {
    Bytes::from_request(req, state)
        .await
        .map_err(|rejection| match rejection {
            BytesRejection::FailedToBufferBody(error)
                if error.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE =>
            {
                BuiltIn::PayloadTooLarge
            }
            other => BuiltIn::MalformedRequest {
                message: other.body_text(),
            },
        })
}

fn has_content_type(req: &Request, accept: impl Fn(&str) -> bool) -> bool {
    req.headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|mime| accept(&mime.trim().to_ascii_lowercase()))
}

/// `application/json` or any `application/<x>+json`.
fn is_json(mime: &str) -> bool {
    mime == JSON
        || mime
            .strip_prefix("application/")
            .is_some_and(|subtype| subtype.ends_with("+json"))
}

fn path_location(root: Location, path: &serde_path_to_error::Path) -> Location {
    use serde_path_to_error::Segment;
    path.iter().fold(root, |location, segment| match segment {
        Segment::Seq { index } => location.join(&index.to_string()),
        Segment::Map { key } => location.join(key),
        // An externally tagged variant is a key in the body: `{"shape": {"Circle": {...}}}`.
        Segment::Enum { variant } => location.join(variant),
        Segment::Unknown => location,
    })
}

/// A `validation-failed` problem with one entry. serde reports a missing field at its parent,
/// so the field name is read back from serde's message.
fn invalid(location: Location, message: &str) -> BuiltIn {
    let location = match missing_field(message) {
        Some(field) => location.join(field),
        None => location,
    };
    BuiltIn::ValidationFailed {
        errors: vec![FieldError {
            location,
            code: None,
            detail: message.to_owned(),
        }],
    }
}

/// The field named in serde's ``missing field `name` `` message
/// (`serde::de::Error::missing_field`), which axum's `Path` prefixes with `Invalid URL: `. Only
/// the start of the message is read: the rest can quote the client's own values.
fn missing_field(message: &str) -> Option<&str> {
    let message = message.strip_prefix("Invalid URL: ").unwrap_or(message);
    let rest = message.strip_prefix("missing field `")?;
    Some(&rest[..rest.find('`')?])
}
