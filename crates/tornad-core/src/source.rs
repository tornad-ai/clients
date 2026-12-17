use crate::{ContentId, Error};
use serde::{Deserialize, Serialize};

/// A locally trusted catalog publisher. Smaller priority values win.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Local source alias, used by --source.
    pub name: String,
    /// Trusted Ed25519 public key in lowercase hex.
    pub public_key: ContentId,
    /// Whether synchronization and search include this source.
    pub enabled: bool,
    /// Lower values take precedence; ties use the source alias.
    pub priority: u32,
}
impl Source {
    /// Check the alias and the encoded Ed25519 key.
    pub fn validate(&self) -> Result<(), Error> {
        validate_source_name(&self.name)?;
        ed25519_dalek::VerifyingKey::from_bytes(&self.public_key.bytes())
            .map_err(|_| Error::Invalid("invalid source Ed25519 public key".into()))?;
        Ok(())
    }
}
/// Validate a source alias before using it in paths or configuration.
pub fn validate_source_name(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
    {
        return Err(Error::Invalid(
            "source aliases use 1–64 lowercase ASCII letters, digits, '-' or '_'".into(),
        ));
    }
    Ok(())
}

/// Reject weak Ed25519 points before accepting a shared identity.
pub fn is_signing_key(key: &[u8; 32]) -> bool {
    ed25519_dalek::VerifyingKey::from_bytes(key).is_ok_and(|k| !k.is_weak())
}

/// Bind a release to its source without changing the manifest or its hash.
pub fn sign_release(id: ContentId, secret: &[u8; 32]) -> String {
    signature(format!("tornad:release:v1:{id}").as_bytes(), secret)
}

/// Sign a small human-readable invitation preview, independent of catalog activation.
pub fn sign_preview(payload: &str, secret: &[u8; 32]) -> String {
    signature(format!("tornad:preview:v1:{payload}").as_bytes(), secret)
}

fn signature(message: &[u8], secret: &[u8; 32]) -> String {
    use ed25519_dalek::{Signer, SigningKey};
    let sig = SigningKey::from_bytes(secret).sign(message);
    sig.to_bytes().iter().map(|b| format!("{b:02x}")).collect()
}
