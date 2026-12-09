//! `Valid<E>` for [validator](https://docs.rs/validator). Types need `validator::Validate`.

use validator::{ValidationErrors, ValidationErrorsKind};

use crate::extract::RuleError;

crate::valid::valid_extractor!("validator", check, validator::Validate);

fn check<T: validator::Validate>(value: &T) -> Result<(), Vec<RuleError>> {
    let Err(report) = value.validate() else {
        return Ok(());
    };
    let mut errors = Vec::new();
    collect(&report, &[], &mut errors);
    // validator keeps fields in a HashMap: sort so the response is stable.
    errors.sort_by(|a, b| (&a.path, &a.code).cmp(&(&b.path, &b.code)));
    Err(errors)
}

fn collect(report: &ValidationErrors, at: &[String], out: &mut Vec<RuleError>) {
    for (field, kind) in report.errors() {
        // validator files struct-level (`schema`) errors under "__all__".
        let mut path = at.to_vec();
        if field != "__all__" {
            path.push(field.to_string());
        }
        match kind {
            ValidationErrorsKind::Field(errors) => {
                out.extend(errors.iter().map(|error| {
                    RuleError {
                        path: path.clone(),
                        code: Some(error.code.to_string()),
                        detail: error
                            .message
                            .as_ref()
                            .map_or_else(|| default_detail(error), ToString::to_string),
                    }
                }));
            }
            ValidationErrorsKind::Struct(inner) => collect(inner, &path, out),
            ValidationErrorsKind::List(items) => {
                for (index, inner) in items {
                    let mut item = path.clone();
                    item.push(index.to_string());
                    collect(inner, &item, out);
                }
            }
        }
    }
}

/// validator has no default messages: name the rule and its parameters, e.g.
/// `failed length (min = 1, max = 50)`.
fn default_detail(error: &validator::ValidationError) -> String {
    let mut params: Vec<_> = error
        .params
        .iter()
        .filter(|(name, _)| *name != "value")
        .map(|(name, value)| format!("{name} = {value}"))
        .collect();
    params.sort();
    if params.is_empty() {
        format!("failed {}", error.code)
    } else {
        format!("failed {} ({})", error.code, params.join(", "))
    }
}
