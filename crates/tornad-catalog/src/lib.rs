//! Immutable SQLite catalog snapshots and atomic filesystem publication.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
mod metadata;
mod snapshot;
mod storage;
mod writer;
pub use snapshot::{Catalog, Entry};
pub use storage::{atomic_write, install_snapshot};
pub use writer::{SnapshotInfo, write_snapshot, write_snapshot_with_info};

/// Catalog or filesystem failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// SQLite could not read or construct a catalog.
    #[error("catalog database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Filesystem operation failed.
    #[error("catalog filesystem error: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid protocol content.
    #[error(transparent)]
    Domain(#[from] tornad_core::Error),
    /// Snapshot metadata is invalid or unsupported.
    #[error("invalid catalog: {0}")]
    Invalid(String),
}
