use crate::{Error, Manifest};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Closed catalog task vocabulary; absent means unknown.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum Task {
    /// Text generation.
    TextGeneration,
    /// Image generation.
    Image,
    /// Video generation.
    Video,
    /// Speech processing or generation.
    Speech,
    /// Joint vision and language.
    VisionLanguage,
    /// A known task outside the named categories.
    Other,
}
impl Task {
    /// Stable protocol and search spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TextGeneration => "text-generation",
            Self::Image => "image",
            Self::Video => "video",
            Self::Speech => "speech",
            Self::VisionLanguage => "vision-language",
            Self::Other => "other",
        }
    }
}
/// Editable metadata authenticated by the catalog, never by the manifest identity.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct ModelMetadata {
    /// Classification, or unknown.
    pub task: Option<Task>,
    /// Unique lowercase ASCII labels, sorted when persisted.
    pub tags: Vec<String>,
    /// Total parameters, or unknown. Zero is invalid.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub parameters: Option<u64>,
    /// Open vocabulary of formats, sorted when persisted.
    pub formats: Vec<String>,
    /// Minimum memory for the lightest variant, or unknown.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub min_memory_bytes: Option<u64>,
    /// Exact manifest path of a Markdown model card.
    pub readme_path: Option<String>,
}
impl ModelMetadata {
    /// Validate JSON-safe numbers, label sets and the model-card reference.
    pub fn validate(&self, manifest: &Manifest) -> Result<(), Error> {
        labels(&self.tags, 64)?;
        labels(&self.formats, 16)?;
        for value in [self.parameters, self.min_memory_bytes]
            .into_iter()
            .flatten()
        {
            if !(1..=9_007_199_254_740_991).contains(&value) {
                return Err(Error::Invalid(
                    "metadata counts must be 1..2^53-1 or null".into(),
                ));
            }
        }
        if let Some(path) = &self.readme_path
            && (!path.to_ascii_lowercase().ends_with(".md")
                || !manifest.files.iter().any(|file| &file.path == path))
        {
            return Err(Error::Invalid(
                "readme_path must name a Markdown file in the same manifest".into(),
            ));
        }
        Ok(())
    }
    /// Return the deterministic storage representation without mutating caller data.
    pub fn normalized(&self, manifest: &Manifest) -> Result<Self, Error> {
        self.validate(manifest)?;
        let mut value = self.clone();
        value.tags.sort();
        value.formats.sort();
        Ok(value)
    }
}
fn labels(values: &[String], maximum: usize) -> Result<(), Error> {
    let mut unique = BTreeSet::new();
    if values.len() > maximum {
        return Err(Error::Invalid("too many metadata labels".into()));
    }
    for value in values {
        let bytes = value.as_bytes();
        if bytes.is_empty()
            || bytes.len() > 64
            || !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit()
            || !bytes
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(b))
            || !unique.insert(value)
        {
            return Err(Error::Invalid(
                "labels must be unique and match [a-z0-9][a-z0-9_-]{0,63}".into(),
            ));
        }
    }
    Ok(())
}
/// Relationship of a namespace to its publisher.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum PublisherKind {
    /// Individual publisher.
    User,
    /// Organization publisher.
    Org,
    /// Unclaimed copy of an upstream namespace.
    Mirror,
}
/// Namespace presentation, stored outside model identity.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct PublisherInfo {
    /// Up to 64 Unicode scalar values without Unicode Cc or Cf characters.
    pub display_name: Option<String>,
    /// Namespace ownership category.
    pub kind: PublisherKind,
}
impl PublisherInfo {
    /// Check display constraints without accessing a catalog or filesystem.
    pub fn validate(&self) -> Result<(), Error> {
        if let Some(name) = &self.display_name
            && (name.chars().count() > 64 || name.chars().any(|c| matches!(
                icu_properties::CodePointMapData::<icu_properties::props::GeneralCategory>::new().get(c),
                icu_properties::props::GeneralCategory::Control | icu_properties::props::GeneralCategory::Format
            )))
        {
            return Err(Error::Invalid(
                "publisher display_name exceeds 64 characters or contains Unicode controls or format characters".into(),
            ));
        }
        Ok(())
    }
}
/// Optional source presentation and service endpoints. Readers ignore unknown keys.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SourceInfo {
    /// Display name.
    pub name: Option<String>,
    /// Publisher homepage (informational only).
    pub homepage: Option<String>,
    /// Optional HTTPS endpoint, unused until the download-ping milestone.
    pub ping_url: Option<String>,
    /// Optional HTTPS takedown endpoint.
    pub takedown_url: Option<String>,
}
impl SourceInfo {
    /// Validate endpoints without issuing requests.
    pub fn validate(&self) -> Result<(), Error> {
        for text in [&self.ping_url, &self.takedown_url].into_iter().flatten() {
            let valid = !text.chars().any(|c| c.is_control() || c.is_whitespace())
                && url::Url::parse(text)
                    .is_ok_and(|url| url.scheme() == "https" && url.host_str().is_some());
            if !valid {
                return Err(Error::Invalid(
                    "ping_url and takedown_url must be absolute HTTPS URLs".into(),
                ));
            }
        }
        Ok(())
    }
    /// Known key/value rows in deterministic key order. Writers cannot emit unknown keys.
    pub fn rows(&self) -> Vec<(&'static str, &str)> {
        [
            ("homepage", &self.homepage),
            ("name", &self.name),
            ("ping_url", &self.ping_url),
            ("takedown_url", &self.takedown_url),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.as_deref().map(|v| (key, v)))
        .collect()
    }
}
