//! `Valid<E>` for [garde](https://docs.rs/garde). Types need `garde::Validate<Context = ()>`.

use garde::error::Kind;

use crate::extract::RuleError;

crate::valid::valid_extractor!("garde", check, garde::Validate<Context = ()>);

fn check<T: garde::Validate<Context = ()>>(value: &T) -> Result<(), Vec<RuleError>> {
    let Err(report) = value.validate() else {
        return Ok(());
    };
    Err(report
        .iter()
        .map(|(path, error)| RuleError {
            // garde's path iterator is hidden from its docs but is the only structured access;
            // its Display form cannot tell a key holding "." from a nested key.
            path: path
                .__iter()
                .rev()
                .filter(|(kind, _)| *kind != Kind::None)
                .map(|(_, key)| key.to_string())
                .collect(),
            code: None,
            detail: error.message().to_owned(),
        })
        .collect())
}
