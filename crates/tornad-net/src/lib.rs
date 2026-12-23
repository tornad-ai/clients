//! Iroh blob transport and authenticated pkarr source discovery.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
mod browser;
pub use browser::BrowserStats;
mod discovery;
mod file;
mod identity;
mod node;
mod proof;
mod sharing;
pub use discovery::{SourceDiscovery, decode_packet, encode_packet};
pub use file::{FileState, check_space, file_state, hash_file};
pub use identity::{create_source_key, read_source_key};
pub use node::{Node, Transfer};
pub use proof::{PROOF_BLOCK, proof_blocks, verify_proof};

/// A recoverable network or persistence failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Transport or backend operation failed.
    #[error("network operation failed: {0}")]
    Network(String),
    /// Local IO failed.
    #[error("network storage error: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid domain value.
    #[error(transparent)]
    Domain(#[from] tornad_core::Error),
    /// No usable provider or malformed request.
    #[error("{0}")]
    Invalid(String),
}
fn network(e: impl std::fmt::Display) -> Error {
    Error::Network(e.to_string())
}

/// Validate a remote endpoint hint before mixing it with known providers.
pub fn valid_endpoint(value: &str) -> bool {
    value.parse::<iroh::EndpointId>().is_ok()
}
