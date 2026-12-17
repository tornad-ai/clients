//! Serialized frontend contracts shared by the CLI and generated UI types.
use crate::{Client, ContentId, Entry, Error, Source};
use serde::Serialize;
use tornad_core::{PublisherInfo, SourceInfo};

/// Resolved version with source-scoped presentation metadata.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SearchHit {
    /// Local source alias.
    pub source: String,
    /// Immutable manifest identity.
    pub id: ContentId,
    /// Version and editable catalog metadata.
    pub entry: Entry,
    /// Publisher information from the selected source, when supplied.
    pub publisher: Option<PublisherInfo>,
    /// Optional source presentation and service endpoints.
    pub source_info: SourceInfo,
}
/// Detail uses the same JSON record as search, without a second catalog shape.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(transparent)]
pub struct ModelDetail(pub SearchHit);
impl std::ops::Deref for ModelDetail {
    type Target = SearchHit;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
/// Configured source plus information from its last accepted snapshot.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SourceView {
    /// Local configuration fields also used by source commands.
    #[serde(flatten)]
    pub config: Source,
    /// Optional presentation from the authenticated snapshot.
    pub info: SourceInfo,
    /// Last accepted sequence, or null before the first sync.
    pub sequence: Option<u64>,
}
impl std::ops::Deref for SourceView {
    type Target = Source;
    fn deref(&self) -> &Self::Target {
        &self.config
    }
}
impl Client {
    fn presentation_catalog(&self, source: &str) -> Result<Option<tornad_catalog::Catalog>, Error> {
        self.sources()
            .into_iter()
            .find(|s| s.name == source)
            .map(|source| self.saved_pointer(&source))
            .transpose()?
            .flatten()
            .map(|pointer| {
                tornad_catalog::Catalog::open(
                    &self
                        .paths
                        .snapshots()
                        .join(format!("{}.sqlite", pointer.catalog)),
                )
                .map_err(Error::from)
            })
            .transpose()
    }
    pub(crate) fn present(&self, hit: tornad_core::SearchHit) -> Result<SearchHit, Error> {
        let catalog = self.presentation_catalog(&hit.source)?;
        present_record(hit, catalog.as_ref())
    }
    pub(crate) fn present_all(
        &self,
        hits: Vec<tornad_core::SearchHit>,
    ) -> Result<Vec<SearchHit>, Error> {
        // Reuse a connection per source even when an empty query returns every model.
        let mut catalogs = std::collections::BTreeMap::new();
        hits.into_iter()
            .map(|hit| {
                let catalog = match catalogs.entry(hit.source.clone()) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(self.presentation_catalog(&hit.source)?)
                    }
                };
                present_record(hit, catalog.as_ref())
            })
            .collect()
    }
    /// Read configured sources without network requests, including disabled sources.
    pub fn source_views(&self) -> Result<Vec<SourceView>, Error> {
        self.sources()
            .into_iter()
            .map(|config| {
                let pointer = self.saved_pointer(&config)?;
                let info = if let Some(pointer) = &pointer {
                    tornad_catalog::Catalog::open(
                        &self
                            .paths
                            .snapshots()
                            .join(format!("{}.sqlite", pointer.catalog)),
                    )?
                    .source_info()?
                } else {
                    SourceInfo::default()
                };
                Ok(SourceView {
                    config,
                    info,
                    sequence: pointer.map(|p| p.seq),
                })
            })
            .collect()
    }
}

fn present_record(
    hit: tornad_core::SearchHit,
    catalog: Option<&tornad_catalog::Catalog>,
) -> Result<SearchHit, Error> {
    // A source may itself be named "local". Only attach its publisher claim
    // when that source actually defines the installed identity.
    let (publisher, source_info) = match catalog {
        Some(catalog) if hit.source != "local" || catalog.contains(hit.id)? => {
            let key = hit.entry.manifest.name.key();
            (
                catalog.publisher_info(key.split('/').next().unwrap_or_default())?,
                catalog.source_info()?,
            )
        }
        _ => (None, SourceInfo::default()),
    };
    Ok(SearchHit {
        source: hit.source,
        id: hit.id,
        entry: hit.entry,
        publisher,
        source_info,
    })
}
