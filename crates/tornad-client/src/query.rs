use crate::{Client, Error, ModelRef};
use std::collections::BTreeSet;
use tornad_catalog::Catalog;

use tornad_core::SearchHit;

impl Client {
    pub(crate) fn all_entries(&self, only: Option<&str>) -> Result<Vec<SearchHit>, Error> {
        if let Some(name) = only {
            self.source(name)?;
        }
        let mut hits = Vec::new();
        for source in self
            .sources()
            .into_iter()
            .filter(|s| s.enabled && only.is_none_or(|name| s.name == name))
        {
            let Some(pointer) = self.saved_pointer(&source)? else {
                continue;
            };
            let path = self
                .paths
                .snapshots()
                .join(format!("{}.sqlite", pointer.catalog));
            for entry in Catalog::open(&path)?.entries()? {
                hits.push(SearchHit {
                    source: source.name.clone(),
                    id: entry.manifest.id()?,
                    entry,
                });
            }
        }
        Ok(hits)
    }
    /// Search local snapshots only, applying source priority before selecting latest versions.
    pub fn search(&self, query: &str, only: Option<&str>) -> Result<Vec<crate::SearchHit>, Error> {
        let all = self.all_entries(only)?;
        let mut matching = BTreeSet::new();
        for source in self
            .sources()
            .into_iter()
            .filter(|s| s.enabled && only.is_none_or(|name| s.name == name))
        {
            if let Some(pointer) = self.saved_pointer(&source)? {
                let db = Catalog::open(
                    &self
                        .paths
                        .snapshots()
                        .join(format!("{}.sqlite", pointer.catalog)),
                )?;
                for e in db.search(query)? {
                    matching.insert((source.name.clone(), e.manifest.id()?));
                }
            }
        }
        let mut result: Vec<_> = tornad_core::select_latest(all)
            .into_iter()
            .filter(|h| matching.contains(&(h.source.clone(), h.id)))
            .collect();
        result.sort_by_key(|h| {
            (
                tornad_core::search_rank(&h.entry.manifest.name, query),
                h.entry.manifest.name.key(),
            )
        });
        self.present_all(result)
    }
    /// Resolve names, explicit versions, full hashes or unambiguous local hash prefixes.
    pub fn info(&self, reference: &str, only: Option<&str>) -> Result<crate::ModelDetail, Error> {
        let selector: ModelRef = reference.parse()?;
        let mut all = self.all_entries(only)?;
        if only.is_none() {
            for installed in self.list()? {
                all.push(SearchHit {
                    source: "local".into(),
                    id: installed.id,
                    entry: tornad_core::CatalogEntry {
                        metadata: None,
                        manifest: installed.manifest,
                        providers: vec![],
                        published: 0,
                    },
                });
            }
        }
        Ok(crate::ModelDetail(
            self.present(tornad_core::resolve_model(all, &selector)?)?,
        ))
    }
}
