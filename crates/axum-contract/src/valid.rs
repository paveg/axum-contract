//! Generates a `Valid<E>` extractor for one validation backend.

/// `valid_extractor!(check)` defines `Valid<E>` for `Json`, `Query`, `Form` and `Path`, where
/// `check(&value)` validates an extracted value and the trait bound is `$bound`.
macro_rules! valid_extractor {
    ($backend:literal, $check:path, $($bound:tt)+) => {
        /// Extracts `E` (`Json<T>`, `Query<T>`, `Form<T>` or `Path<T>`) and validates `T` with
        #[doc = concat!($backend, ".")]
        /// Every failure becomes an RFC 9457 problem response; see [`BuiltIn`](crate::BuiltIn).
        #[derive(Debug, Clone, Copy, Default)]
        pub struct Valid<E>(pub E);

        impl<T, S> axum::extract::FromRequest<S> for Valid<axum::Json<T>>
        where
            T: serde::de::DeserializeOwned + $($bound)+,
            S: Send + Sync,
        {
            type Rejection = crate::BuiltIn;

            async fn from_request(
                req: axum::extract::Request,
                state: &S,
            ) -> Result<Self, Self::Rejection> {
                let (value, source) = crate::extract::json(req, state).await?;
                $check(&value).map_err(|errors| crate::extract::rule_errors::<T>(&source, errors))?;
                Ok(Self(axum::Json(value)))
            }
        }

        impl<T, S> axum::extract::FromRequest<S> for Valid<axum::Form<T>>
        where
            T: serde::de::DeserializeOwned + $($bound)+,
            S: Send + Sync,
        {
            type Rejection = crate::BuiltIn;

            async fn from_request(
                req: axum::extract::Request,
                state: &S,
            ) -> Result<Self, Self::Rejection> {
                let (value, source) = crate::extract::form(req, state).await?;
                $check(&value).map_err(|errors| crate::extract::rule_errors::<T>(&source, errors))?;
                Ok(Self(axum::Form(value)))
            }
        }

        impl<T, S> axum::extract::FromRequestParts<S> for Valid<axum::extract::Query<T>>
        where
            T: serde::de::DeserializeOwned + Send + $($bound)+,
            S: Send + Sync,
        {
            type Rejection = crate::BuiltIn;

            fn from_request_parts(
                parts: &mut axum::http::request::Parts,
                _state: &S,
            ) -> impl std::future::Future<Output = Result<Self, Self::Rejection>> + Send {
                let result = crate::extract::query::<T>(parts).and_then(|(value, source)| {
                    $check(&value).map_err(|errors| crate::extract::rule_errors::<T>(&source, errors))?;
                    Ok(Self(axum::extract::Query(value)))
                });
                std::future::ready(result)
            }
        }

        impl<T, S> axum::extract::FromRequestParts<S> for Valid<axum::extract::Path<T>>
        where
            T: serde::de::DeserializeOwned + Send + $($bound)+,
            S: Send + Sync,
        {
            type Rejection = crate::BuiltIn;

            async fn from_request_parts(
                parts: &mut axum::http::request::Parts,
                state: &S,
            ) -> Result<Self, Self::Rejection> {
                let (value, source) = crate::extract::path(parts, state).await?;
                $check(&value).map_err(|errors| crate::extract::rule_errors::<T>(&source, errors))?;
                Ok(Self(axum::extract::Path(value)))
            }
        }

        impl<T: schemars::JsonSchema> crate::ContractInput for Valid<axum::Json<T>> {
            fn describe(spec: &mut crate::OperationSpec, generator: &mut schemars::SchemaGenerator) {
                crate::valid::json_body::<T>(spec, generator);
                spec.add_problems::<crate::BuiltIn>(generator, Some(crate::builtin::BODY_PROBLEMS));
            }
        }

        impl<T: schemars::JsonSchema> crate::ContractInput for Valid<axum::Form<T>> {
            fn describe(spec: &mut crate::OperationSpec, generator: &mut schemars::SchemaGenerator) {
                let problems = if crate::valid::form::<T>(spec, generator) {
                    crate::builtin::BODY_PROBLEMS
                } else {
                    crate::builtin::QUERY_PROBLEMS
                };
                spec.add_problems::<crate::BuiltIn>(generator, Some(problems));
            }
        }

        impl<T: schemars::JsonSchema> crate::ContractInput for Valid<axum::extract::Query<T>> {
            fn describe(spec: &mut crate::OperationSpec, generator: &mut schemars::SchemaGenerator) {
                spec.set_query(generator.subschema_for::<T>().to_value());
                spec.add_problems::<crate::BuiltIn>(generator, Some(crate::builtin::QUERY_PROBLEMS));
            }
        }

        impl<T: schemars::JsonSchema> crate::ContractInput for Valid<axum::extract::Path<T>> {
            fn describe(spec: &mut crate::OperationSpec, generator: &mut schemars::SchemaGenerator) {
                spec.set_path_params(generator.subschema_for::<T>().to_value());
                spec.add_problems::<crate::BuiltIn>(generator, Some(crate::builtin::PATH_PROBLEMS));
            }
        }
    };
}

pub(crate) use valid_extractor;

use axum::http::Method;
use schemars::{JsonSchema, SchemaGenerator};

use crate::OperationSpec;

/// Records a JSON request body of `T` (used by `Valid<Json<T>>`).
pub(crate) fn json_body<T: JsonSchema>(spec: &mut OperationSpec, generator: &mut SchemaGenerator) {
    spec.set_body(
        crate::extract::JSON,
        generator.subschema_for::<T>().to_value(),
    );
}

/// Records a form of `T`: query parameters on GET and HEAD, which never read a body, and a
/// request body otherwise (used by `Valid<Form<T>>`). Returns whether it is a body.
pub(crate) fn form<T: JsonSchema>(
    spec: &mut OperationSpec,
    generator: &mut SchemaGenerator,
) -> bool {
    let schema = generator.subschema_for::<T>().to_value();
    if *spec.method() == Method::GET || *spec.method() == Method::HEAD {
        spec.set_query(schema);
        false
    } else {
        spec.set_body(crate::extract::FORM, schema);
        true
    }
}
