use crate::{ContentId, Error, OFFICIAL_SOURCE, OFFICIAL_SOURCE_KEY, Source};
use serde::Serialize;

/// A suggestion. Only an explicit user action can commit trust.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Invitation {
    /// Suggested local alias.
    pub name: String,
    /// Fingerprint to check independently.
    pub key: ContentId,
    /// Usable without contacting the website.
    pub uri: String,
    /// Optional publisher-signed preview. Only available in the publishing home.
    pub preview: Option<String>,
    /// Shareable landing page.
    pub url: String,
}

/// Build links without putting a credential or local path in either one.
pub fn invite(name: &str, key: ContentId) -> Result<Invitation, Error> {
    let source = Source {
        name: name.into(),
        public_key: key,
        enabled: true,
        priority: 100,
    };
    source.validate()?;
    if name.starts_with('-')
        || (name == OFFICIAL_SOURCE && key.to_string() != OFFICIAL_SOURCE_KEY)
        || !tornad_core::is_signing_key(&key.bytes())
    {
        return Err(Error::Invalid("invalid source invitation".into()));
    }
    Ok(Invitation {
        preview: None,
        name: name.into(),
        key,
        uri: format!("tornad://source/{key}?name={name}"),
        url: format!("https://beta.tornad.ai/s/{key}?name={name}"),
    })
}

/// Accept only canonical hosts and fixed arguments. Never follow redirects or access the network.
pub fn parse_invite(link: &str) -> Result<Invitation, Error> {
    let invalid = || Error::Invalid("expected a Tornad source link".into());
    let link = match link.split_once("#preview=") {
        None => link,
        Some((base, preview))
            if base.starts_with("https://")
                && preview.len() <= 1800
                && preview.split_once('.').is_some_and(|(sig, body)| {
                    sig.len() == 128
                        && !body.is_empty()
                        && sig
                            .bytes()
                            .chain(body.bytes())
                            .all(|b| b.is_ascii_hexdigit())
                }) =>
        {
            base
        }
        _ => return Err(invalid()),
    };
    let rest = [
        "tornad://source/",
        "https://beta.tornad.ai/s/",
        "https://tornad.ai/s/",
    ]
    .iter()
    .find_map(|prefix| link.strip_prefix(prefix))
    .ok_or_else(invalid)?;
    let (hex, name) = rest.split_once("?name=").ok_or_else(invalid)?;
    let key: ContentId = hex.parse()?;
    if hex != key.to_string() {
        return Err(invalid());
    }
    invite(name, key)
}

// No provider IDs, descriptions or paths. Preview labels are never used as commands.
pub(crate) fn preview(
    entries: &[crate::Entry],
    seq: u64,
    secret: &[u8; 32],
) -> Result<String, Error> {
    let mut models = Vec::new();
    for entry in entries.iter().take(6) {
        let m = &entry.manifest;
        let size = m
            .files
            .iter()
            .try_fold(0u64, |sum, file| sum.checked_add(file.size))
            .ok_or_else(|| Error::Invalid("model size overflow".into()))?;
        models.push((m.name.to_string(), &m.version, size.to_string()));
        if serde_json::to_vec(&models)?.len() > 760 {
            models.pop();
            break;
        }
    }
    let bytes = serde_json::to_vec(&(seq.to_string(), entries.len(), models))?;
    let payload: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let sig = tornad_core::sign_preview(&payload, secret);
    Ok(format!("#preview={sig}.{payload}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_canonical_suggestion_round_trips() {
        let key = OFFICIAL_SOURCE_KEY.parse().unwrap();
        let i = invite("studio", key).unwrap();
        for link in [&i.uri, &i.url] {
            assert_eq!(parse_invite(link).unwrap(), i);
            for bad in ["&key=x", "#x", "/a", "%00", "\n"] {
                assert!(parse_invite(&format!("{link}{bad}")).is_err());
            }
        }
        assert!(parse_invite(&i.url.replace(".ai/", ".ai.example/")).is_err());
        assert!(invite("tornad", ContentId::from_bytes(crate::public_key(&[3; 32]))).is_err());
        assert!(invite("-bad", key).is_err());
        assert!(invite("x", ContentId::from_bytes([0; 32])).is_err());
    }
}
