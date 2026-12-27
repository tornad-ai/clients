//! Frontend-independent use cases for the tornad CLI and future desktop app.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
mod config;
mod download;
mod invitation;
pub use invitation::{Invitation, invite, parse_invite};
mod layout;
mod mirror;
mod publish;
mod query;
mod replication;
mod report;
mod seed;
mod selection;
mod source_publish;
mod sync;
mod transfer;

pub use config::{
    Client, MIN_UPLOAD_LIMIT, OFFICIAL_SOURCE, OFFICIAL_SOURCE_KEY, Paths, official_source,
};
pub use download::{DownloadOptions, Installed, Removed};
pub use mirror::{MirrorLine, MirrorSummary, Refused, readme_license, retain, walk};
pub use publish::{Credentials, DeviceCode, Published, PushSummary, Pushed};
pub use report::{Challenge, report_url, seeder_counts};
pub use source_publish::{SignedCatalog, sign_catalog, sign_snapshot};
pub use tornad_net::{BrowserStats, create_source_key, read_source_key};
mod view;
pub use view::{ModelDetail, SearchHit, SourceView};
#[cfg(feature = "ts")]
pub mod bindings;
pub use tornad_catalog::Entry;
pub use tornad_core::{
    ContentId, Manifest, ModelFile, ModelName, ModelRef, Pointer, Source, Upstream, public_key,
};

/// Typed progress for terminal, GUI, or other consumers.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A blob transfer is starting.
    Started {
        /// File or operation label.
        name: String,
        /// Expected maximum size.
        size: u64,
    },
    /// Absolute bytes available for the named blob.
    Progress {
        /// File or operation label.
        name: String,
        /// Verified byte count.
        bytes: u64,
    },
    /// The blob was already present locally.
    Cached {
        /// File or operation label.
        name: String,
    },
    /// A named blob has finished transferring and passed transport verification.
    Finished {
        /// File or operation label.
        name: String,
    },
    /// One source catalog has been activated.
    Synced {
        /// Local source alias.
        source: String,
        /// Accepted source sequence.
        seq: u64,
    },
    /// A version was published to a site.
    Published {
        /// `namespace/model`.
        name: String,
        /// Content id, lowercase hex.
        id: String,
        /// Model page.
        url: String,
        /// False when the site already had these exact bytes.
        created: bool,
    },
    /// A seeding node is listening.
    Serving {
        /// Public endpoint key.
        id: String,
        /// JSON endpoint address for direct dialing.
        address: String,
    },
    /// An optional operation failed while the main service remains available.
    Warning {
        /// Actionable diagnostic.
        message: String,
    },
}
/// Errors retain their cause across the frontend boundary.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid protocol content.
    #[error(transparent)]
    Domain(#[from] tornad_core::Error),
    /// Snapshot access or publication failed.
    #[error(transparent)]
    Catalog(#[from] tornad_catalog::Error),
    /// Peer transport or DHT lookup failed.
    #[error(transparent)]
    Network(#[from] tornad_net::Error),
    /// Local filesystem failure.
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid persisted configuration.
    #[error("configuration or state JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    /// User action is needed to complete the operation.
    #[error("{0}")]
    Invalid(String),
    /// The caller stopped the operation. Downloaded bytes are kept, so it resumes.
    #[error("stopped; get the model again to resume")]
    Cancelled,
}
