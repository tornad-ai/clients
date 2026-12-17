//! Pure, versioned contracts shared by all tornad frontends and publishers.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod catalog;
mod id;
mod manifest;
mod pointer;
mod source;

pub use catalog::{CatalogEntry, SearchHit, resolve_model, select_latest};
pub use id::{ContentId, ModelName, ModelRef};
pub use manifest::{Manifest, ModelFile, Upstream, validate_path};
pub use pointer::{FIXTURE_SECRET, Pointer, SignedPointer, next_seq, public_key};
pub use source::{Source, is_signing_key, sign_preview, sign_release, validate_source_name};

/// A malformed or unauthenticated protocol value.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No catalog entry matches the requested name or content identity.
    #[error(
        "model not found; run tornad sync, select --source, or use a full tornad: id with --from"
    )]
    NotFound,
    /// Input violates a domain invariant.
    #[error("{0}")]
    Invalid(String),
    /// JSON could not be parsed or canonicalized.
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// A source signature did not authenticate the payload.
    #[error("invalid source signature; check the source public key")]
    Signature,
}

/// Encode a value using RFC 8785 canonical JSON.
pub fn canonical<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, Error> {
    Ok(serde_json_canonicalizer::to_vec(value)?)
}

/// Rank a case-insensitive search match. Smaller values are more relevant.
pub fn search_rank(name: &ModelName, query: &str) -> u8 {
    let name = name.key();
    let query = query.to_ascii_lowercase();
    if name == query {
        0
    } else if name.split('/').nth(1) == Some(query.as_str()) {
        1
    } else if name.contains(&query) {
        2
    } else {
        3
    }
}

mod metadata;
pub use metadata::{ModelMetadata, PublisherInfo, PublisherKind, SourceInfo, Task};
