use crate::Error;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// A complete BLAKE3 digest. JSON uses lowercase hexadecimal without a prefix.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", ts(type = "string"))]
pub struct ContentId([u8; 32]);

impl ContentId {
    /// Hash exactly the supplied bytes.
    pub fn of(bytes: &[u8]) -> Self {
        Self(*blake3::hash(bytes).as_bytes())
    }
    /// Construct from a raw digest.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
    /// Return the raw digest for transport adapters.
    pub fn bytes(self) -> [u8; 32] {
        self.0
    }
    /// Return the shareable, source-independent identifier.
    pub fn share_id(self) -> String {
        format!("tornad:{self}")
    }
}
impl fmt::Display for ContentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", blake3::Hash::from_bytes(self.0).to_hex())
    }
}
impl From<ContentId> for String {
    fn from(id: ContentId) -> Self {
        id.to_string()
    }
}
impl TryFrom<String> for ContentId {
    type Error = Error;
    fn try_from(s: String) -> Result<Self, Error> {
        s.parse()
    }
}
impl FromStr for ContentId {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        if s.len() != 64 || !is_hex(s) {
            return Err(Error::Invalid(
                "expected 64 lowercase hexadecimal characters".into(),
            ));
        }
        let hash = blake3::Hash::from_hex(s).map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(Self(*hash.as_bytes()))
    }
}
fn is_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A source-scoped namespace/model name, preserving display case.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", ts(type = "string"))]
pub struct ModelName(String);
impl ModelName {
    /// Case-folded lookup key; names are restricted to ASCII.
    pub fn key(&self) -> String {
        self.0.to_ascii_lowercase()
    }
    /// The spelling selected by the publisher.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for ModelName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl From<ModelName> for String {
    fn from(v: ModelName) -> Self {
        v.0
    }
}
impl TryFrom<String> for ModelName {
    type Error = Error;
    fn try_from(v: String) -> Result<Self, Error> {
        v.parse()
    }
}
impl FromStr for ModelName {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        let parts: Vec<_> = s.split('/').collect();
        if parts.len() != 2
            || parts.iter().any(|p| {
                p.is_empty()
                    || p.len() > 128
                    || *p == "."
                    || *p == ".."
                    || !p
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        {
            return Err(Error::Invalid(
                "expected namespace/model using ASCII letters, numbers, '.', '_' or '-'".into(),
            ));
        }
        Ok(Self(s.into()))
    }
}

/// A user's model selection, before catalog resolution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ModelRef {
    /// Name with an optional publisher-defined version label.
    Name(ModelName, Option<String>),
    /// Complete, globally meaningful content identifier.
    Id(ContentId),
    /// Prefix resolved only against local catalogs.
    Prefix(String),
}
impl FromStr for ModelRef {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        if let Some(h) = s.strip_prefix("tornad:") {
            return match h.len() {
                64 => Ok(Self::Id(h.parse()?)),
                12..=63 if is_hex(h) => Ok(Self::Prefix(h.into())),
                _ => Err(Error::Invalid(
                    "a tornad: id needs 12–64 lowercase hexadecimal characters".into(),
                )),
            };
        }
        let (name, version) = match s.split_once('@') {
            Some((name, version)) => {
                validate_version(version)?;
                (name, Some(version.into()))
            }
            None => (s, None),
        };
        Ok(Self::Name(name.parse()?, version))
    }
}

pub(crate) fn validate_version(s: &str) -> Result<(), Error> {
    if s.is_empty()
        || s.len() > 128
        || s.chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '@')
    {
        return Err(Error::Invalid(
            "version labels must be 1–128 bytes without whitespace, controls or '@'".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_versions_follow_publisher_rules() {
        let ModelRef::Name(name, version) = "Qwen/Qwen-Image@a1b2c3d".parse().unwrap() else {
            panic!()
        };
        assert_eq!(name.key(), "qwen/qwen-image");
        assert_eq!(name.as_str(), "Qwen/Qwen-Image");
        assert_eq!(version.as_deref(), Some("a1b2c3d"));
        for invalid in ["Qwen", "q/a/b", "qwеn/model", "q/m@", "q/m@x@y", "q/m@a\nb"] {
            assert!(invalid.parse::<ModelRef>().is_err(), "{invalid}");
        }
    }
    #[test]
    fn prefixes_are_local_and_have_a_minimum_length() {
        assert!(matches!(
            "tornad:123456abcdef".parse::<ModelRef>().unwrap(),
            ModelRef::Prefix(_)
        ));
        assert!("tornad:123".parse::<ModelRef>().is_err());
        assert!("tornad:ABCDEF123456".parse::<ModelRef>().is_err());
        let id = ContentId::of(b"abc");
        assert_eq!(
            id.to_string(),
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );
        assert_eq!(id.share_id().parse::<ModelRef>().unwrap(), ModelRef::Id(id));
    }
}
