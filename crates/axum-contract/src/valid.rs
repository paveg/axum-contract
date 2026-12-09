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
                $check(&value).map_err(|errors| crate::extract::rule_errors(&source, errors))?;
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
                $check(&value).map_err(|errors| crate::extract::rule_errors(&source, errors))?;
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
                    $check(&value).map_err(|errors| crate::extract::rule_errors(&source, errors))?;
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
                $check(&value).map_err(|errors| crate::extract::rule_errors(&source, errors))?;
                Ok(Self(axum::extract::Path(value)))
            }
        }
    };
}

pub(crate) use valid_extractor;
