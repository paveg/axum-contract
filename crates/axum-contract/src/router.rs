//! `ContractRouter`: an axum `Router` that records each route's contract.

use std::future::Future;

use axum::Router;
use axum::handler::Handler;
use axum::http::Method;
use axum::routing::MethodRouter;
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;

use crate::contract::{
    ConflictingProblem, Contract, ContractInput, ContractOutput, OperationSpec, assemble,
};

type Describe = fn(&mut OperationSpec, &mut SchemaGenerator, &mut SchemaGenerator);

/// A handler whose extractors implement [`ContractInput`] and whose return type implements
/// [`ContractOutput`]. Implemented for every such async function of up to 16 arguments.
pub trait ContractHandler<T> {
    /// Records the handler's contract: its extractors with `input` (what the server reads),
    /// its return type with `output` (what it sends).
    fn describe(
        spec: &mut OperationSpec,
        input: &mut SchemaGenerator,
        output: &mut SchemaGenerator,
    );
}

impl<F, Fut, Res> ContractHandler<((),)> for F
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Res>,
    Res: ContractOutput,
{
    fn describe(
        spec: &mut OperationSpec,
        _input: &mut SchemaGenerator,
        output: &mut SchemaGenerator,
    ) {
        <Res as ContractOutput>::describe(spec, output);
    }
}

macro_rules! impl_contract_handler {
    ([$($ty:ident),*], $last:ident) => {
        impl<F, Fut, Res, M, $($ty,)* $last> ContractHandler<(M, $($ty,)* $last,)> for F
        where
            F: FnOnce($($ty,)* $last,) -> Fut,
            Fut: Future<Output = Res>,
            Res: ContractOutput,
            $($ty: ContractInput,)*
            $last: ContractInput,
        {
            fn describe(spec: &mut OperationSpec, input: &mut SchemaGenerator, output: &mut SchemaGenerator) {
                $(<$ty as ContractInput>::describe(spec, input);)*
                <$last as ContractInput>::describe(spec, input);
                <Res as ContractOutput>::describe(spec, output);
            }
        }
    };
}

impl_contract_handler!([], T1);
impl_contract_handler!([T1], T2);
impl_contract_handler!([T1, T2], T3);
impl_contract_handler!([T1, T2, T3], T4);
impl_contract_handler!([T1, T2, T3, T4], T5);
impl_contract_handler!([T1, T2, T3, T4, T5], T6);
impl_contract_handler!([T1, T2, T3, T4, T5, T6], T7);
impl_contract_handler!([T1, T2, T3, T4, T5, T6, T7], T8);
impl_contract_handler!([T1, T2, T3, T4, T5, T6, T7, T8], T9);
impl_contract_handler!([T1, T2, T3, T4, T5, T6, T7, T8, T9], T10);
impl_contract_handler!([T1, T2, T3, T4, T5, T6, T7, T8, T9, T10], T11);
impl_contract_handler!([T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11], T12);
impl_contract_handler!([T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12], T13);
impl_contract_handler!(
    [T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13],
    T14
);
impl_contract_handler!(
    [T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13, T14],
    T15
);
impl_contract_handler!(
    [
        T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13, T14, T15
    ],
    T16
);

/// An axum `MethodRouter` plus the contract of each method on it. Build it with
/// [`routing`](crate::routing) functions and pass it to [`ContractRouter::route`].
#[must_use]
pub struct ContractMethodRouter<S = ()> {
    router: MethodRouter<S>,
    methods: Vec<(Method, Describe)>,
}

macro_rules! method_fns {
    ($($name:ident => $method:ident),* $(,)?) => {
        impl<S: Clone + Send + Sync + 'static> ContractMethodRouter<S> {
            $(
                #[doc = concat!("Adds a `", stringify!($method), "` handler.")]
                pub fn $name<H, T>(mut self, handler: H) -> Self
                where
                    H: Handler<T, S> + ContractHandler<T>,
                    T: 'static,
                {
                    self.router = self.router.$name(handler);
                    self.methods.push((Method::$method, <H as ContractHandler<T>>::describe));
                    self
                }
            )*
        }

        /// Functions that start a [`ContractMethodRouter`], like `axum::routing::{get, post, ...}`.
        pub mod routing {
            use axum::handler::Handler;

            use super::{ContractHandler, ContractMethodRouter};

            $(
                #[doc = concat!("Routes `", stringify!($method), "` to `handler`.")]
                pub fn $name<H, T, S>(handler: H) -> ContractMethodRouter<S>
                where
                    H: Handler<T, S> + ContractHandler<T>,
                    T: 'static,
                    S: Clone + Send + Sync + 'static,
                {
                    ContractMethodRouter {
                        router: axum::routing::MethodRouter::new(),
                        methods: Vec::new(),
                    }
                    .$name(handler)
                }
            )*
        }
    };
}

method_fns!(
    get => GET,
    post => POST,
    put => PUT,
    patch => PATCH,
    delete => DELETE,
    head => HEAD,
    options => OPTIONS,
);

/// An axum [`Router`] that records the contract of every route added with
/// [`route`](Self::route).
#[must_use]
pub struct ContractRouter<S = ()> {
    router: Router<S>,
    operations: Vec<(Method, String, Describe)>,
}

impl<S: Clone + Send + Sync + 'static> Default for ContractRouter<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: Clone + Send + Sync + 'static> ContractRouter<S> {
    /// An empty router.
    pub fn new() -> Self {
        Self {
            router: Router::new(),
            operations: Vec::new(),
        }
    }

    /// Adds a route and records its contract.
    pub fn route(mut self, path: &str, method_router: ContractMethodRouter<S>) -> Self {
        for (method, describe) in method_router.methods {
            self.operations.push((method, path.to_owned(), describe));
        }
        self.router = self.router.route(path, method_router.router);
        self
    }

    /// Adds a plain axum route that stays out of the contract, such as a health check.
    pub fn route_untracked(mut self, path: &str, method_router: MethodRouter<S>) -> Self {
        self.router = self.router.route(path, method_router);
        self
    }

    /// The axum router and the contract of every tracked route.
    ///
    /// # Errors
    ///
    /// When two declarations of one problem `type` differ in status, title or members.
    pub fn split(self) -> Result<(Router<S>, Contract), ConflictingProblem> {
        let settings = SchemaSettings::draft2020_12()
            .with(|settings| settings.definitions_path = "/components/schemas".into());
        let mut input = settings.clone().for_deserialize().into_generator();
        let mut output = settings.for_serialize().into_generator();
        // Described in sorted order, so that schema names given out on a clash (`User`,
        // `User2`) do not depend on the order routes were added in.
        let mut operations = self.operations;
        operations.sort_by(|a, b| (&a.1, a.0.as_str()).cmp(&(&b.1, b.0.as_str())));
        let operations = operations
            .into_iter()
            .map(|(method, path, describe)| {
                let mut spec = OperationSpec {
                    method,
                    ..OperationSpec::default()
                };
                describe(&mut spec, &mut input, &mut output);
                let problems = std::mem::take(&mut spec.problems)
                    .iter()
                    .flat_map(|pending| pending.resolve(&mut output))
                    .collect();
                (path, spec, problems)
            })
            .collect();
        let contract = assemble(operations, input, output)?;
        Ok((self.router, contract))
    }
}
