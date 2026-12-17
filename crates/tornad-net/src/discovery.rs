use crate::{Error, network};
use pkarr::{Client, Keypair, PublicKey, ResolvePolicy, SignedPacket, dns::rdata::RData};
use tornad_core::{ContentId, Pointer};

/// DHT-backed source pointer resolver. This uses pkarr's mainline client;
/// iroh address discovery currently uses its own n0-mainline implementation.
pub struct SourceDiscovery(Client);
impl SourceDiscovery {
    /// Start the mainline DHT client.
    pub fn new() -> Result<Self, Error> {
        Ok(Self(Client::builder().build().map_err(network)?))
    }
    /// Resolve a signed source packet and return its authenticated pointer and portable bytes.
    pub async fn resolve(&self, key: ContentId) -> Result<(Pointer, Vec<u8>), Error> {
        let public = PublicKey::try_from(&key.bytes()).map_err(network)?;
        let packet = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            self.0.resolve(&public, ResolvePolicy::NetworkOnly),
        )
        .await
        .map_err(network)?
        .map_err(network)?;
        let bytes = packet.as_bytes().to_vec();
        Ok((decode_packet(&bytes, key)?, bytes))
    }
    /// Republish an already signed packet without possessing the source private key.
    pub async fn republish(&self, bytes: &[u8], key: ContentId) -> Result<(), Error> {
        decode_packet(bytes, key)?;
        let packet = verified_packet(bytes, key)?;
        tokio::time::timeout(std::time::Duration::from_secs(30), self.0.publish(&packet))
            .await
            .map_err(network)?
            .map_err(network)?;
        Ok(())
    }
}
fn verified_packet(bytes: &[u8], key: ContentId) -> Result<SignedPacket, Error> {
    if bytes.len() < 104 || bytes.len() > 1104 || bytes[..32] != key.bytes() {
        return Err(Error::Invalid(
            "invalid pkarr packet length or source key".into(),
        ));
    }
    let public = PublicKey::try_from(&key.bytes()).map_err(network)?;
    SignedPacket::from_relay_payload(&public, &bytes[32..].to_vec().into()).map_err(network)
}
/// Verify the full pkarr signature and decode the unique _tornad TXT pointer.
pub fn decode_packet(bytes: &[u8], key: ContentId) -> Result<Pointer, Error> {
    let packet = verified_packet(bytes, key)?;
    let records: Vec<_> = packet.resource_records("_tornad").collect();
    if records.len() != 1 {
        return Err(Error::Invalid(
            "source must publish exactly one _tornad TXT record".into(),
        ));
    }
    let RData::TXT(txt) = &records[0].rdata else {
        return Err(Error::Invalid("source pointer is not TXT".into()));
    };
    let text: String = txt.clone().try_into().map_err(network)?;
    let pointer: Pointer = serde_json::from_str(&text).map_err(network)?;
    pointer.validate()?;
    if packet.timestamp().as_u64() != pointer.seq {
        return Err(Error::Invalid(
            "pkarr timestamp must match pointer sequence".into(),
        ));
    }
    Ok(pointer)
}
/// Build a signed packet for publishers and deterministic offline fixtures.
pub fn encode_packet(pointer: &Pointer, secret: &[u8; 32]) -> Result<Vec<u8>, Error> {
    pointer.validate()?;
    let text = String::from_utf8(tornad_core::canonical(pointer)?).map_err(network)?;
    let packet = SignedPacket::builder()
        .txt(
            "_tornad".try_into().map_err(network)?,
            text.as_str().try_into().map_err(network)?,
            3600,
        )
        .timestamp(pointer.seq.into())
        .sign(&Keypair::from_secret_key(secret))
        .map_err(network)?;
    Ok(packet.as_bytes().to_vec())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packet_authentication_rejects_wrong_key_and_tampering() {
        let secret = [7; 32];
        let key = ContentId::from_bytes(Keypair::from_secret_key(&secret).public_key().to_bytes());
        let pointer = Pointer {
            v: 1,
            seq: 42,
            catalog: ContentId::of(b"catalog"),
            stats: None,
            providers: vec![key],
            mirrors: Vec::new(),
        };
        let mut bytes = encode_packet(&pointer, &secret).unwrap();
        assert_eq!(decode_packet(&bytes, key).unwrap(), pointer);
        assert!(decode_packet(&bytes, ContentId::of(b"other")).is_err());
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert!(decode_packet(&bytes, key).is_err());
        assert!(decode_packet(&[], key).is_err());
    }
}
