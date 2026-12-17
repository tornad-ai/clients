use crate::{ContentId, Error, Manifest, ModelRef};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A catalog version with discovery metadata kept outside immutable model identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct CatalogEntry {
    /// Immutable model manifest.
    pub manifest: Manifest,
    /// Provider endpoint public keys, encoded as lowercase hexadecimal.
    pub providers: Vec<ContentId>,
    /// Editable catalog metadata, absent in older snapshots.
    #[serde(default)]
    pub metadata: Option<crate::ModelMetadata>,
    /// Publication order; determines latest independently of version spelling.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub published: u64,
}
impl CatalogEntry {
    /// Validate bounded metadata before persistence or resolution.
    pub fn validate(&self) -> Result<(), Error> {
        self.manifest.validate()?;
        if let Some(metadata) = &self.metadata {
            metadata.validate(&self.manifest)?;
        }
        if self.published > 9_007_199_254_740_991 || self.providers.len() > 64 {
            return Err(Error::Invalid(
                "publication order or provider count exceeds limits".into(),
            ));
        }
        Ok(())
    }
}
/// Resolved catalog record with source provenance.
#[derive(Clone, Debug, Serialize)]
pub struct SearchHit {
    /// Local source alias.
    pub source: String,
    /// Canonical manifest digest.
    pub id: ContentId,
    /// Manifest and mutable discovery metadata.
    pub entry: CatalogEntry,
}
/// Select latest versions from records ordered by source priority.
/// The first source to define a name owns that name, including all its versions.
pub fn select_latest(records: Vec<SearchHit>) -> Vec<SearchHit> {
    let mut by_name: BTreeMap<String, SearchHit> = BTreeMap::new();
    for hit in records {
        let key = hit.entry.manifest.name.key();
        match by_name.get(&key) {
            None => {
                by_name.insert(key, hit);
            }
            Some(old)
                if old.source == hit.source
                    && (hit.entry.published, hit.id) > (old.entry.published, old.id) =>
            {
                by_name.insert(key, hit);
            }
            _ => {}
        }
    }
    by_name.into_values().collect()
}
/// Resolve a selection against records ordered by source priority.
/// Content identities ignore name shadowing. Prefixes must identify exactly one hash.
pub fn resolve_model(records: Vec<SearchHit>, selector: &ModelRef) -> Result<SearchHit, Error> {
    let mut matches = Vec::new();
    match selector {
        ModelRef::Name(name, version) => {
            let first = records
                .iter()
                .find(|h| h.entry.manifest.name.key() == name.key())
                .map(|h| h.source.clone());
            for hit in records {
                if Some(&hit.source) == first.as_ref()
                    && hit.entry.manifest.name.key() == name.key()
                    && version
                        .as_ref()
                        .is_none_or(|v| hit.entry.manifest.version == *v)
                {
                    matches.push(hit);
                }
            }
            matches.sort_by_key(|h| std::cmp::Reverse((h.entry.published, h.id)));
            if let Some(hit) = matches.into_iter().next() {
                return Ok(hit);
            }
        }
        _ => {
            for hit in records {
                let matches_id = match selector {
                    ModelRef::Id(id) => hit.id == *id,
                    ModelRef::Prefix(prefix) => hit.id.to_string().starts_with(prefix),
                    _ => false,
                };
                if matches_id && !matches.iter().any(|h: &SearchHit| h.id == hit.id) {
                    matches.push(hit);
                }
            }
            if matches.len() > 1 {
                return Err(Error::Invalid(
                    "ambiguous hash prefix; use more characters".into(),
                ));
            }
            if let Some(hit) = matches.pop() {
                return Ok(hit);
            }
        }
    }
    Err(Error::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(source: &str, version: &str, published: u64, hash: &str) -> SearchHit {
        let manifest = Manifest {
            v: 1,
            name: "Qwen/Test".parse().unwrap(),
            version: version.into(),
            license: "MIT".into(),
            description: String::new(),
            files: vec![crate::ModelFile {
                path: "w.gguf".into(),
                size: 0,
                hash: ContentId::of(b""),
            }],
            upstream: None,
        };
        SearchHit {
            source: source.into(),
            id: hash.parse().unwrap(),
            entry: CatalogEntry {
                metadata: None,
                manifest,
                providers: vec![],
                published,
            },
        }
    }
    #[test]
    fn priority_precedes_version_and_latest_uses_publication_order() {
        let a = hit("primary", "zzz", 1, &"a".repeat(64));
        let b = hit("primary", "aaa", 2, &"b".repeat(64));
        let c = hit("secondary", "other", 99, &"c".repeat(64));
        let records = vec![a, b.clone(), c.clone()];
        assert_eq!(select_latest(records.clone())[0].id, b.id);
        assert!(matches!(
            resolve_model(records.clone(), &"qwen/test@other".parse().unwrap()),
            Err(Error::NotFound)
        ));
        assert_eq!(
            resolve_model(records, &ModelRef::Id(c.id)).unwrap().source,
            "secondary"
        );
    }
    #[test]
    fn ambiguous_prefix_does_not_silently_choose_a_model() {
        let a = hit(
            "a",
            "v1",
            1,
            &format!("{}{}", "a".repeat(12), "b".repeat(52)),
        );
        let b = hit(
            "b",
            "v2",
            2,
            &format!("{}{}", "a".repeat(12), "c".repeat(52)),
        );
        assert!(resolve_model(vec![a.clone(), b], &ModelRef::Prefix("a".repeat(12))).is_err());
        assert_eq!(
            resolve_model(
                vec![a.clone(), a.clone()],
                &ModelRef::Prefix("a".repeat(12))
            )
            .unwrap()
            .id,
            a.id
        );
    }
}
