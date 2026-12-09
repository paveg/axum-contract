use std::sync::OnceLock;

/// The base URI, fixed on first use: by [`set_problem_base`], or as "no base" by the first
/// [`problem_type_uri`] call. Fixing it keeps a contract and the responses of one process in
/// agreement.
static PROBLEM_BASE: OnceLock<Option<Base>> = OnceLock::new();

/// A base URI split for RFC 3986 §5.2 resolution: `<origin><path>`, where `path` ends with `/`.
#[derive(Debug, PartialEq, Eq)]
struct Base {
    scheme: String,
    origin: String,
    path: String,
}

impl Base {
    fn parse(base: &str) -> Result<Self, String> {
        let invalid = |why: &str| format!("problem base {base:?} {why}");
        if !has_scheme(base) {
            return Err(invalid(
                "must be an absolute URI, such as https://api.example.com/problems/",
            ));
        }
        if base.contains(['?', '#']) {
            return Err(invalid("must not have a query or fragment"));
        }
        let (scheme, rest) = base.split_once(':').unwrap_or_default();
        let Some(authority_and_path) = rest.strip_prefix("//") else {
            return Err(invalid("must have an authority (scheme://host/...)"));
        };
        let path_start = authority_and_path
            .find('/')
            .unwrap_or(authority_and_path.len());
        let path = &authority_and_path[path_start..];
        if !path.ends_with('/') {
            return Err(invalid("must end with `/`"));
        }
        Ok(Self {
            scheme: scheme.to_owned(),
            origin: base[..base.len() - path.len()].to_owned(),
            path: path.to_owned(),
        })
    }

    /// RFC 3986 §5.2.2 for a base without query or fragment.
    fn resolve(&self, reference: &str) -> String {
        if has_scheme(reference) {
            return reference.to_owned();
        }
        if reference.starts_with("//") {
            return format!("{}:{reference}", self.scheme);
        }
        let split = reference.find(['?', '#']).unwrap_or(reference.len());
        let (path, suffix) = reference.split_at(split);
        let path = if path.is_empty() {
            self.path.clone()
        } else if path.starts_with('/') {
            remove_dot_segments(path)
        } else {
            remove_dot_segments(&format!("{}{path}", self.path))
        };
        format!("{}{path}{suffix}", self.origin)
    }
}

/// RFC 3986 §5.2.4 for an absolute path (both callers pass one starting with `/`, so the
/// rules for leading `./` and `../` never apply).
fn remove_dot_segments(path: &str) -> String {
    let mut input = path;
    let mut output = String::new();
    while !input.is_empty() {
        if input.starts_with("/./") || input == "/." {
            input = if input == "/." { "/" } else { &input[2..] };
        } else if input.starts_with("/../") || input == "/.." {
            input = if input == "/.." { "/" } else { &input[3..] };
            output.truncate(output.rfind('/').unwrap_or(0));
        } else {
            let end = input
                .char_indices()
                .skip(1)
                .find(|&(_, c)| c == '/')
                .map_or(input.len(), |(i, _)| i);
            output.push_str(&input[..end]);
            input = &input[end..];
        }
    }
    output
}

/// Sets the base URI that every relative problem `type` is resolved against, such as
/// `https://api.example.com/problems/`. Call it once at startup, before anything builds a
/// contract or a problem response: the first of those fixes the base.
///
/// # Errors
///
/// When the base is not an absolute `scheme://authority/path/` URI ending with `/` (without query
/// or fragment), or when the base is already fixed.
pub fn set_problem_base(base: impl Into<String>) -> Result<(), String> {
    let base = base.into();
    let parsed = Base::parse(&base)?;
    PROBLEM_BASE.set(Some(parsed)).map_err(|_| {
        format!(
            "problem base {base:?} comes too late: the base is already fixed by an earlier \
             set_problem_base or by the first resolved problem type"
        )
    })
}

/// Resolves a problem `type` against the base set with [`set_problem_base`] (RFC 3986 §5.2).
///
/// A `type` with a URI scheme (`https://...`, `urn:...`, `about:blank`) is returned as is. Without
/// a base, every `type` is returned as is, and the base can no longer be set.
#[must_use]
pub fn problem_type_uri(type_ref: &str) -> String {
    match PROBLEM_BASE.get_or_init(|| None) {
        Some(base) => base.resolve(type_ref),
        None => type_ref.to_owned(),
    }
}

/// Resolves `reference` against `base` (RFC 3986 §5.2), for tests.
#[doc(hidden)]
pub fn resolve_reference(base: &str, reference: &str) -> Result<String, String> {
    Base::parse(base).map(|base| base.resolve(reference))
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
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a problem enum",
    note = "derive Problem on the error type, so the contract can list what it answers with"
)]
pub trait ProblemCatalog {
    /// Every problem type this error can produce, in declaration order.
    const PROBLEM_TYPES: &'static [ProblemType];
}
