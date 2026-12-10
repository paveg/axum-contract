//! A notes API on Cloudflare Workers, built with axum-contract.
//!
//! workers-rs runs on one thread, so JavaScript-backed values such as `KvStore` are not `Send`,
//! and axum wants `Send` handlers. Two helpers from `worker::send` bridge that:
//! `SendWrapper` around the store, and `#[worker::send]` on each handler.
//!
//! The handlers are generic over [`Notes`], so the contract test (tests/contract.rs) runs them
//! natively against [`MemoryNotes`] while the Worker uses [`KvNotes`].

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::{Path, State};
use axum_contract::garde::Valid;
use axum_contract::{ContractRouter, Problem, routing};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use worker::send::SendWrapper;

/// Where notes are kept.
pub trait Notes: Clone + Send + Sync + 'static {
    /// The note stored under `id`, if any.
    fn get(&self, id: &str) -> impl Future<Output = Result<Option<String>, NoteError>>;
    /// Stores `text` under `id`.
    fn put(&self, id: &str, text: &str) -> impl Future<Output = Result<(), NoteError>>;
}

/// Notes in a Workers KV namespace.
#[derive(Clone)]
pub struct KvNotes(pub SendWrapper<worker::kv::KvStore>);

impl Notes for KvNotes {
    async fn get(&self, id: &str) -> Result<Option<String>, NoteError> {
        Ok(self.0.get(id).text().await?)
    }

    async fn put(&self, id: &str, text: &str) -> Result<(), NoteError> {
        Ok(self.0.put(id, text)?.execute().await?)
    }
}

/// Notes in memory, for tests.
#[derive(Clone, Default)]
pub struct MemoryNotes(Arc<Mutex<HashMap<String, String>>>);

impl Notes for MemoryNotes {
    async fn get(&self, id: &str) -> Result<Option<String>, NoteError> {
        Ok(self
            .0
            .lock()
            .map_err(|_| NoteError::Poisoned)?
            .get(id)
            .cloned())
    }

    async fn put(&self, id: &str, text: &str) -> Result<(), NoteError> {
        self.0
            .lock()
            .map_err(|_| NoteError::Poisoned)?
            .insert(id.to_owned(), text.to_owned());
        Ok(())
    }
}

/// The path of one note.
#[derive(Deserialize, JsonSchema, garde::Validate)]
pub struct NoteId {
    #[garde(length(chars, min = 1, max = 64))]
    id: String,
}

/// A note's new text.
#[derive(Deserialize, JsonSchema, garde::Validate)]
pub struct NoteText {
    #[garde(length(chars, min = 1, max = 500))]
    text: String,
}

/// A stored note.
#[derive(Serialize, JsonSchema)]
pub struct Note {
    id: String,
    text: String,
}

/// What reading or writing a note can fail with.
#[derive(Debug, thiserror::Error, Problem)]
pub enum NoteError {
    /// No note has this id.
    #[error("no note has the id {id}")]
    #[problem(type = "note-not-found", status = 404, title = "Note not found")]
    NotFound {
        /// The id asked for.
        id: String,
    },
    /// KV failed; the detail is masked.
    #[error("kv: {0}")]
    #[problem(type = "storage", status = 503, title = "Storage unavailable")]
    Kv(#[from] worker::kv::KvError),
    /// The in-memory store's lock was poisoned.
    #[error("the in-memory store's lock was poisoned")]
    #[problem(type = "storage", status = 503, title = "Storage unavailable")]
    Poisoned,
}

#[worker::send]
async fn read<N: Notes>(
    State(notes): State<N>,
    Valid(Path(NoteId { id })): Valid<Path<NoteId>>,
) -> Result<Json<Note>, NoteError> {
    match notes.get(&id).await? {
        Some(text) => Ok(Json(Note { id, text })),
        None => Err(NoteError::NotFound { id }),
    }
}

#[worker::send]
async fn write<N: Notes>(
    State(notes): State<N>,
    Valid(Path(NoteId { id })): Valid<Path<NoteId>>,
    Valid(Json(NoteText { text })): Valid<Json<NoteText>>,
) -> Result<Json<Note>, NoteError> {
    notes.put(&id, &text).await?;
    Ok(Json(Note { id, text }))
}

/// The API, for any store.
pub fn app<N: Notes>() -> ContractRouter<N> {
    ContractRouter::new().route("/notes/{id}", routing::get(read::<N>).put(write::<N>))
}

#[cfg(target_arch = "wasm32")]
#[worker::event(fetch)]
async fn fetch(
    req: worker::HttpRequest,
    env: worker::Env,
    _ctx: worker::Context,
) -> worker::Result<axum::http::Response<axum::body::Body>> {
    use std::sync::OnceLock;

    use tower_service::Service;

    // An isolate serves many requests: build the router and check its problem types once.
    static ROUTER: OnceLock<axum::Router<KvNotes>> = OnceLock::new();
    let router = ROUTER.get_or_init(|| {
        axum_contract::set_problem_base("https://notes.example.com/problems/")
            .expect("a valid base URI");
        app::<KvNotes>().split().expect("problem types agree").0
    });
    let notes = KvNotes(SendWrapper::new(env.kv("NOTES")?));
    Ok(router.clone().with_state(notes).call(req).await?)
}
