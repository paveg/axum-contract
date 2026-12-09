use std::sync::OnceLock;

static PROBLEM_BASE: OnceLock<String> = OnceLock::new();

/// Sets the base URI that every relative problem `type` is resolved against, such as
/// `https://api.example.com/problems/`. Call it once at startup, before the first response.
///
/// # Errors
///
/// Returns the rejected base when one was already set.
pub fn set_problem_base(base: impl Into<String>) -> Result<(), String> {
    PROBLEM_BASE.set(base.into())
}

/// Resolves a problem `type` against the base set with [`set_problem_base`].
///
/// A `type` with a URI scheme (`https://...`, `urn:...`, `about:blank`) is returned as is. Any
/// other `type`, such as `email-taken`, is appended to the base; without a base it stays a
/// relative reference.
#[must_use]
pub fn problem_type_uri(type_ref: &str) -> String {
    match PROBLEM_BASE.get() {
        Some(base) if !has_scheme(type_ref) => format!("{base}{type_ref}"),
        _ => type_ref.to_owned(),
    }
}

/// RFC 3986 §3.1: `scheme = ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )` followed by `:`.
fn has_scheme(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// One problem type an error can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProblemType {
    /// The `type`, relative (resolved with [`problem_type_uri`]) or absolute.
    pub type_ref: &'static str,
    /// The `title`.
    pub title: &'static str,
    /// The HTTP status.
    pub status: u16,
    /// Whether the response keeps `detail` and extensions although the status is 500 or above.
    pub expose: bool,
}

/// An error type whose problem types are known at compile time. `#[derive(Problem)]`
/// implements it.
pub trait ProblemCatalog {
    /// Every problem type this error can produce, in declaration order.
    const PROBLEM_TYPES: &'static [ProblemType];
}
