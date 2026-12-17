use crate::{Client, ContentId, Error, Event, Pointer, Source};
use tornad_catalog::{atomic_write, install_snapshot};
use tornad_net::{Node, SourceDiscovery, decode_packet};

/// Largest catalog snapshot a client accepts.
const SNAPSHOT_LIMIT: u64 = 256 * 1024 * 1024;

/// The snapshot from the first HTTPS mirror whose bytes hash to the signed catalog id.
async fn from_mirrors(pointer: &Pointer) -> Result<Vec<u8>, Error> {
    let mut errors = Vec::new();
    if pointer.mirrors.is_empty() {
        return Err(Error::Invalid("no https mirror".into()));
    }
    let http = crate::publish::http()?;
    for mirror in &pointer.mirrors {
        let url = format!("{mirror}{}", pointer.catalog);
        match download(&http, &url).await {
            Ok(bytes) if ContentId::of(&bytes) == pointer.catalog => return Ok(bytes),
            Ok(_) => errors.push(format!("{url}: bytes do not match the signed catalog")),
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }
    Err(Error::Invalid(errors.join("; ")))
}

async fn download(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, reqwest::Error> {
    let mut response = http.get(url).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > SNAPSHOT_LIMIT {
            // Too large for a catalog; the hash check rejects the truncated bytes.
            break;
        }
    }
    Ok(bytes)
}

impl Client {
    pub(crate) fn saved_pointer(&self, source: &Source) -> Result<Option<Pointer>, Error> {
        match std::fs::read(self.paths.packet(source)) {
            Ok(bytes) => Ok(Some(decode_packet(&bytes, source.public_key)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    /// Verify and activate a signed snapshot supplied offline. Also used after network sync.
    pub fn import_snapshot(
        &self,
        source_name: &str,
        packet: &[u8],
        snapshot: &[u8],
    ) -> Result<Pointer, Error> {
        let source = self.source(source_name)?;
        let pointer = decode_packet(packet, source.public_key)?;
        pointer.check_successor(self.saved_pointer(source)?.as_ref())?;
        install_snapshot(&self.paths.snapshots(), snapshot, pointer.catalog)?;
        // One commit point contains both the active catalog hash and accepted sequence.
        atomic_write(&self.paths.packet(source), packet)?;
        Ok(pointer)
    }
    /// Refresh enabled sources. Failures are isolated per source and reported after all are tried.
    pub async fn sync(&self, only: Option<&str>, mut emit: impl FnMut(Event)) -> Result<(), Error> {
        if let Some(name) = only {
            self.source(name)?;
        }
        let sources: Vec<_> = self
            .sources()
            .into_iter()
            .filter(|s| s.enabled && only.is_none_or(|name| s.name == name))
            .collect();
        if sources.is_empty() {
            return Err(Error::Invalid(
                "no enabled sources; add one with tornad source add <name> <public-key>".into(),
            ));
        }
        let discovery = SourceDiscovery::new()?;
        let node = Node::restricted(&self.paths.node(), self.local_only).await?;
        let mut errors = Vec::new();
        for source in sources {
            let result = async {
                let (pointer, packet) = discovery.resolve(source.public_key).await?;
                pointer.check_successor(self.saved_pointer(&source)?.as_ref())?;
                let bytes = match from_mirrors(&pointer).await {
                    Ok(bytes) => bytes,
                    Err(e) if pointer.providers.is_empty() => return Err(e),
                    Err(_) => {
                        let providers: Vec<_> =
                            pointer.providers.iter().map(ToString::to_string).collect();
                        node.fetch(pointer.catalog, &providers, SNAPSHOT_LIMIT, |_| {})
                            .await?;
                        node.read(pointer.catalog, SNAPSHOT_LIMIT).await?
                    }
                };
                self.import_snapshot(&source.name, &packet, &bytes)?;
                emit(Event::Synced {
                    source: source.name.clone(),
                    seq: pointer.seq,
                });
                Ok::<_, Error>(())
            }
            .await;
            if let Err(e) = result {
                errors.push(format!("{}: {e}", source.name));
            }
        }
        node.shutdown().await?;
        if !errors.is_empty() {
            return Err(Error::Invalid(errors.join("\n")));
        }
        Ok(())
    }
}
