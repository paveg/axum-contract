use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::ser::SerializeMap;
use serde_json::{Map, Value};

use crate::catalog::problem_type_uri;

/// The media type of every problem response (RFC 9457 §6.1).
pub const PROBLEM_JSON_CONTENT_TYPE: &str = "application/problem+json";

/// The member names RFC 9457 §3.1 defines. An extension member with one of these names is
/// dropped: the standard member always wins.
pub(crate) const STANDARD_MEMBERS: [&str; 5] = ["type", "title", "status", "detail", "instance"];

/// An RFC 9457 Problem Details object.
///
/// Statuses of 500 and above are masked whenever the problem is serialized, as a response or
/// through [`Serialize`]: the body keeps `type`, `title`, `status` and `instance`, and drops
/// `detail` and every extension member, so internal error text never reaches the client. Call
/// [`ProblemDetails::expose`] to send them anyway. The getters still return every member.
///
/// A relative `type` is resolved against the base set with
/// [`set_problem_base`](crate::set_problem_base) when the problem is serialized.
// Boxed so that `Result<T, ProblemDetails>` stays small (clippy::result_large_err).
#[derive(Debug, Clone, PartialEq)]
pub struct ProblemDetails(Box<Members>);

#[derive(Debug, Clone, PartialEq)]
struct Members {
    type_uri: String,
    title: Option<String>,
    status: StatusCode,
    detail: Option<String>,
    instance: Option<String>,
    extensions: Map<String, Value>,
    expose: bool,
}

impl ProblemDetails {
    /// A problem of type `about:blank` whose title is the status's reason phrase.
    #[must_use]
    pub fn new(status: StatusCode) -> Self {
        Self(Box::new(Members {
            type_uri: "about:blank".to_owned(),
            title: status.canonical_reason().map(str::to_owned),
            status,
            detail: None,
            instance: None,
            extensions: Map::new(),
            expose: false,
        }))
    }

    /// Sets `type`, the URI reference that identifies the problem type.
    #[must_use]
    pub fn with_type(mut self, type_uri: impl Into<String>) -> Self {
        self.0.type_uri = type_uri.into();
        self
    }

    /// Sets `title`, a short summary of the problem type.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.0.title = Some(title.into());
        self
    }

    /// Sets `detail`, an explanation of this occurrence.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.0.detail = Some(detail.into());
        self
    }

    /// Sets `instance`, a URI reference that identifies this occurrence.
    #[must_use]
    pub fn with_instance(mut self, instance: impl Into<String>) -> Self {
        self.0.instance = Some(instance.into());
        self
    }

    /// Adds an extension member. A value that fails to serialize becomes `null`.
    #[must_use]
    pub fn with_extension(mut self, name: impl Into<String>, value: impl Serialize) -> Self {
        let value = serde_json::to_value(value).unwrap_or(Value::Null);
        self.0.extensions.insert(name.into(), value);
        self
    }

    /// Sends `detail` and extension members even when the status is 500 or above.
    #[must_use]
    pub fn expose(mut self) -> Self {
        self.0.expose = true;
        self
    }

    /// The `type` member as set; serializing resolves a relative one against the base.
    #[must_use]
    pub fn type_uri(&self) -> &str {
        &self.0.type_uri
    }

    /// The `title` member.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.0.title.as_deref()
    }

    /// The `status` member.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        self.0.status
    }

    /// The `detail` member.
    #[must_use]
    pub fn detail(&self) -> Option<&str> {
        self.0.detail.as_deref()
    }

    /// The `instance` member.
    #[must_use]
    pub fn instance(&self) -> Option<&str> {
        self.0.instance.as_deref()
    }

    /// The extension members.
    #[must_use]
    pub fn extensions(&self) -> &Map<String, Value> {
        &self.0.extensions
    }

    /// Whether the response drops `detail` and the extension members.
    #[must_use]
    pub fn is_masked(&self) -> bool {
        self.0.status.as_u16() >= 500 && !self.0.expose
    }

    /// The problem as the client receives it: masked when [`is_masked`](Self::is_masked).
    #[must_use]
    pub fn to_response_body(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

impl Serialize for ProblemDetails {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let masked = self.is_masked();
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("type", &problem_type_uri(&self.0.type_uri))?;
        if let Some(title) = &self.0.title {
            map.serialize_entry("title", title)?;
        }
        map.serialize_entry("status", &self.0.status.as_u16())?;
        if let (Some(detail), false) = (&self.0.detail, masked) {
            map.serialize_entry("detail", detail)?;
        }
        if let Some(instance) = &self.0.instance {
            map.serialize_entry("instance", instance)?;
        }
        for (name, value) in &self.0.extensions {
            if !masked && !STANDARD_MEMBERS.contains(&name.as_str()) {
                map.serialize_entry(name, value)?;
            }
        }
        map.end()
    }
}

impl IntoResponse for ProblemDetails {
    fn into_response(self) -> Response {
        #[cfg(feature = "tracing")]
        if self.is_masked() {
            let extensions = Value::Object(self.0.extensions.clone());
            tracing::error!(
                problem.type = %self.0.type_uri,
                problem.status = self.0.status.as_u16(),
                problem.detail = self.0.detail.as_deref(),
                problem.extensions = %extensions,
                "masked problem details",
            );
        }
        let body = serde_json::to_vec(&self).unwrap_or_default();
        let mut response = (self.0.status, body).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static(PROBLEM_JSON_CONTENT_TYPE),
        );
        response
    }
}

/// Converts an error into a [`ProblemDetails`].
///
/// Implement it for your own error types. Every `IntoProblem` converts into `ProblemDetails`
/// with `?`, so a handler can return `Result<T, ProblemDetails>`.
pub trait IntoProblem {
    /// Builds the problem for this error.
    fn into_problem(self) -> ProblemDetails;
}

impl<E: IntoProblem> From<E> for ProblemDetails {
    fn from(error: E) -> Self {
        error.into_problem()
    }
}
