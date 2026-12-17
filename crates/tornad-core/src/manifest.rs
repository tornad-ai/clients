use crate::{ContentId, Error, ModelName, canonical, id::validate_version};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Immutable description of one model release. Providers deliberately live elsewhere.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Protocol version, currently 1.
    pub v: u32,
    /// Source-scoped name, with publisher display case.
    pub name: ModelName,
    /// Publisher-defined label; not necessarily SemVer.
    pub version: String,
    /// Model license supplied by the publisher.
    pub license: String,
    /// Human-readable description.
    pub description: String,
    /// Files in canonical path order.
    pub files: Vec<ModelFile>,
    /// Optional provenance for a mirrored repository.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub upstream: Option<Upstream>,
}
/// Provenance retained when mirroring an upstream model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Upstream {
    /// Original repository id (for example Qwen/Qwen-Image).
    pub repo: String,
    /// Original immutable commit or revision.
    pub revision: String,
}
/// A file's portable path, size and content hash.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct ModelFile {
    /// Relative forward-slash path inside the model directory.
    pub path: String,
    /// Exact size in bytes, restricted to the RFC 8785 safe integer range.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub size: u64,
    /// BLAKE3 of the raw file bytes.
    pub hash: ContentId,
}
impl Manifest {
    /// Validate domain rules, including portable paths and exact JSON integers.
    pub fn validate(&self) -> Result<(), Error> {
        if self.v != 1 {
            return Err(Error::Invalid("unsupported manifest version".into()));
        }
        validate_version(&self.version)?;
        if self.files.is_empty()
            || self.files.len() > 100_000
            || self.license.is_empty()
            || self.license.len() > 1024
            || self.description.len() > 16_384
        {
            return Err(Error::Invalid(
                "manifest needs a license and 1–100000 files, within metadata limits".into(),
            ));
        }
        let mut paths = BTreeSet::new();
        let mut total = 0u64;
        for file in &self.files {
            validate_path(&file.path)?;
            if file.size > 9_007_199_254_740_991 {
                return Err(Error::Invalid(
                    "file size exceeds the JSON safe integer range".into(),
                ));
            }
            total = total
                .checked_add(file.size)
                .ok_or_else(|| Error::Invalid("total model size overflows u64".into()))?;
            if !paths.insert(file.path.to_ascii_lowercase()) {
                return Err(Error::Invalid(
                    "duplicate file path, including case-insensitive collisions".into(),
                ));
            }
        }
        for path in &paths {
            for (i, _) in path.match_indices('/') {
                if paths.contains(&path[..i]) {
                    return Err(Error::Invalid("a file is also used as a directory".into()));
                }
            }
        }
        if let Some(origin) = &self.upstream
            && (origin.repo.is_empty()
                || origin.repo.len() > 512
                || origin.revision.is_empty()
                || origin.revision.len() > 256)
        {
            return Err(Error::Invalid(
                "upstream repo and revision must be bounded, nonempty values".into(),
            ));
        }
        Ok(())
    }
    /// Validate and serialize in canonical JSON, sorting files by path.
    pub fn bytes(&self) -> Result<Vec<u8>, Error> {
        self.validate()?;
        let mut normalized = self.clone();
        normalized.files.sort_by(|a, b| a.path.cmp(&b.path));
        canonical(&normalized)
    }
    /// Immutable model identity, independent of source and provider addresses.
    pub fn id(&self) -> Result<ContentId, Error> {
        Ok(ContentId::of(&self.bytes()?))
    }
    /// Parse a manifest, rejecting unknown fields and invalid domain values.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(Error::Invalid("manifest exceeds 16 MiB".into()));
        }
        let value: Self = serde_json::from_slice(bytes)?;
        value.validate()?;
        Ok(value)
    }
    /// Sum of file sizes, checked for overflow by validation.
    pub fn total_size(&self) -> Result<u64, Error> {
        self.validate()?;
        Ok(self.files.iter().map(|f| f.size).sum())
    }
}

/// Reject paths that escape the output directory or alias on supported platforms.
pub fn validate_path(path: &str) -> Result<(), Error> {
    let bad = || Error::Invalid(format!("unsafe or non-portable model path: {path:?}"));
    if path.is_empty() || path.len() > 1024 || !path.is_ascii() {
        return Err(bad());
    }
    for segment in path.split('/') {
        if segment.is_empty()
            || segment.len() > 255
            || segment == "."
            || segment == ".."
            || segment.ends_with(['.', ' '])
            || segment
                .bytes()
                .any(|b| b < 32 || b == 127 || b"\\:*?\"<>|".contains(&b))
        {
            return Err(bad());
        }
        let stem = segment
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9'))
        {
            return Err(bad());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn model() -> Manifest {
        Manifest {
            v: 1,
            name: "Qwen/Test".parse().unwrap(),
            version: "main-commit".into(),
            license: "MIT".into(),
            description: "fixture".into(),
            files: vec![ModelFile {
                path: "model.gguf".into(),
                size: 3,
                hash: ContentId::of(b"abc"),
            }],
            upstream: None,
        }
    }
    #[test]
    fn canonical_identity_is_stable_and_metadata_sensitive() {
        let m = model();
        let bytes = m.bytes().unwrap();
        assert_eq!(
            Manifest::parse(&bytes).unwrap().id().unwrap(),
            m.id().unwrap()
        );
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "{\"description\":\"fixture\",\"files\":[{\"hash\":\"6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85\",\"path\":\"model.gguf\",\"size\":3}],\"license\":\"MIT\",\"name\":\"Qwen/Test\",\"v\":1,\"version\":\"main-commit\"}"
        );
        let mut changed = m.clone();
        changed.version = "other".into();
        assert_ne!(m.id().unwrap(), changed.id().unwrap());
    }
    #[test]
    fn rejects_escaping_aliasing_and_overflowing_files() {
        for path in [
            "../x", "/x", "a/./b", "C:x", "a\\b", "CON.txt", "x.", "a//b",
        ] {
            assert!(validate_path(path).is_err(), "{path}");
        }
        let mut m = model();
        m.files.push(m.files[0].clone());
        assert!(m.validate().is_err());
        m.files[1].path = "MODEL.gguf".into();
        assert!(m.validate().is_err());
        m.files[1].path = "model.gguf/child".into();
        assert!(m.validate().is_err());
        m.files.pop();
        m.files[0].size = u64::MAX;
        assert!(m.validate().is_err());
    }
}
