use crate::{ContentId, Error, canonical};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

/// Mutable source state. Its canonical bytes are authenticated by pkarr on the wire.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pointer {
    /// Pointer protocol version, currently 1.
    pub v: u32,
    /// Monotonically increasing publication sequence, in the JSON safe integer range.
    pub seq: u64,
    /// Hash of the complete SQLite catalog snapshot.
    pub catalog: ContentId,
    /// Optional separately updated statistics blob.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub stats: Option<ContentId>,
    /// Iroh endpoint public keys, encoded as 64 lowercase hex characters.
    pub providers: Vec<ContentId>,
    /// HTTPS base URLs serving the snapshot at `<url><catalog hex>`. The catalog hash makes
    /// them untrusted, so an indexer can publish without running a peer-to-peer node.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub mirrors: Vec<String>,
}
/// An `https://` base URL ending in `/`, with no whitespace or control characters.
fn mirror_url(url: &str) -> bool {
    url.len() <= 200
        && url.len() > "https://".len() + 1
        && url.starts_with("https://")
        && url.ends_with('/')
        && url.chars().all(|c| c.is_ascii_graphic())
}
impl Pointer {
    /// Reject unsupported, oversized or unreachable pointer records.
    pub fn validate(&self) -> Result<(), Error> {
        if self.v != 1
            || self.seq > 9_007_199_254_740_991
            || self.providers.is_empty() && self.mirrors.is_empty()
            || self.providers.len() > 8
            || self.mirrors.len() > 4
            || !self.mirrors.iter().all(|m| mirror_url(m))
            || canonical(self)?.len() > 800
        {
            return Err(Error::Invalid(
                "pointer must use v1, a safe sequence, 1–8 providers or 1–4 https mirrors ending in /, and at most 800 bytes".into(),
            ));
        }
        Ok(())
    }
    /// Accept equal records idempotently; reject rollback and sequence equivocation.
    pub fn check_successor(&self, previous: Option<&Self>) -> Result<(), Error> {
        self.validate()?;
        if let Some(old) = previous
            && (self.seq < old.seq || (self.seq == old.seq && self != old))
        {
            return Err(Error::Invalid(
                "source rollback or conflicting sequence detected; keeping the previous catalog"
                    .into(),
            ));
        }
        Ok(())
    }
}
impl std::fmt::Display for Pointer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.validate().map_err(|_| std::fmt::Error)?;
        let bytes = canonical(self).map_err(|_| std::fmt::Error)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| std::fmt::Error)?;
        f.write_str(text)
    }
}
impl std::str::FromStr for Pointer {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self, Error> {
        if text.len() > 800 {
            return Err(Error::Invalid("pointer exceeds 800 bytes".into()));
        }
        let pointer: Self = serde_json::from_str(text)?;
        pointer.validate()?;
        Ok(pointer)
    }
}
/// Portable signature envelope for offline fixtures and catalog exchange.
/// Live source discovery uses pkarr's signed DNS packet instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedPointer {
    /// Authenticated content pointer.
    pub pointer: Pointer,
    /// Ed25519 signature bytes; source key is supplied out of band.
    pub signature: Vec<u8>,
}
impl SignedPointer {
    /// Sign an offline pointer using a publisher's secret key bytes.
    pub fn sign(pointer: Pointer, secret: &[u8; 32]) -> Result<Self, Error> {
        pointer.validate()?;
        let signature = SigningKey::from_bytes(secret)
            .sign(&canonical(&pointer)?)
            .to_bytes()
            .to_vec();
        Ok(Self { pointer, signature })
    }
    /// Authenticate against the configured source key.
    pub fn verify(&self, public: &[u8; 32]) -> Result<(), Error> {
        self.pointer.validate()?;
        let key = VerifyingKey::from_bytes(public).map_err(|_| Error::Signature)?;
        let signature = Signature::from_slice(&self.signature).map_err(|_| Error::Signature)?;
        key.verify_strict(&canonical(&self.pointer)?, &signature)
            .map_err(|_| Error::Signature)
    }
}
/// Secret key of the public developer fixtures. Anyone can sign with it, so publishers refuse it.
pub const FIXTURE_SECRET: [u8; 32] = [7; 32];
/// Sequence for a new pointer: the time in microseconds, strictly after the last accepted one,
/// so a restart or a clock step backwards never looks like a rollback.
pub fn next_seq(now_us: u64, last: Option<u64>) -> u64 {
    last.map_or(now_us, |last| now_us.max(last + 1))
}
/// Derive the public verification key from publisher secret bytes.
pub fn public_key(secret: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(secret).verifying_key().to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_pointer_needs_a_provider_or_an_https_mirror() {
        let mut p = Pointer {
            v: 1,
            seq: 2,
            catalog: ContentId::of(b"snapshot"),
            stats: None,
            providers: Vec::new(),
            mirrors: Vec::new(),
        };
        assert!(p.validate().is_err());
        p.mirrors = vec!["https://tornad.ai/v1/catalogs/".into()];
        p.validate().unwrap();
        assert!(
            String::from_utf8(canonical(&p).unwrap())
                .unwrap()
                .contains("mirrors")
        );
        for bad in [
            "http://tornad.ai/v1/catalogs/",
            "https://tornad.ai/v1/catalogs",
            "https:///",
            "https://tornad.ai/a b/",
        ] {
            p.mirrors = vec![bad.into()];
            assert!(p.validate().is_err(), "{bad}");
        }
        p.mirrors = vec!["https://a.example/".into(); 5];
        assert!(p.validate().is_err());
        // Pointers without mirrors keep their bytes, so earlier signatures stay valid.
        p.mirrors.clear();
        p.providers = vec![ContentId::of(b"peer")];
        assert!(
            !String::from_utf8(canonical(&p).unwrap())
                .unwrap()
                .contains("mirrors")
        );
    }
    #[test]
    fn authenticates_and_rejects_rollback_and_equivocation() {
        let p = Pointer {
            v: 1,
            seq: 2,
            catalog: ContentId::of(b"snapshot"),
            stats: None,
            providers: vec![ContentId::of(b"peer")],
            mirrors: Vec::new(),
        };
        let secret = [7; 32];
        let public = SigningKey::from_bytes(&secret).verifying_key().to_bytes();
        let mut signed = SignedPointer::sign(p.clone(), &secret).unwrap();
        signed.verify(&public).unwrap();
        signed.pointer.seq += 1;
        assert!(signed.verify(&public).is_err());
        p.check_successor(Some(&p)).unwrap();
        assert!(p.check_successor(Some(&signed.pointer)).is_err());
        let mut other = p.clone();
        other.catalog = ContentId::of(b"other");
        assert!(other.check_successor(Some(&p)).is_err());
    }
    #[test]
    fn next_seq_follows_the_clock_and_never_goes_back() {
        assert_eq!(next_seq(500, None), 500);
        assert_eq!(next_seq(500, Some(100)), 500);
        assert_eq!(next_seq(500, Some(500)), 501);
        assert_eq!(next_seq(500, Some(900)), 901);
    }
}
