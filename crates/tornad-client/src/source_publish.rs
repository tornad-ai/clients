use crate::{Client, ContentId, Entry, Error, Installed, Pointer, Source};
use std::{collections::HashSet, path::Path, time::SystemTime};
use tornad_catalog::write_snapshot;
use tornad_core::{FIXTURE_SECRET, next_seq, public_key};
use tornad_net::{Node, SourceDiscovery, encode_packet};

/// A catalog snapshot and the signed packet that announces it.
#[derive(Clone, Debug)]
pub struct SignedCatalog {
    /// The signed pointer.
    pub pointer: Pointer,
    /// The pkarr packet carrying the pointer, as published on the DHT.
    pub packet: Vec<u8>,
    /// The SQLite snapshot the pointer names.
    pub snapshot: Vec<u8>,
}

/// Build a snapshot of `entries` and sign a pointer to it, served by the iroh `providers` and
/// the HTTPS `mirrors`. Nothing is stored or announced.
pub fn sign_snapshot(
    entries: &[Entry],
    providers: Vec<ContentId>,
    mirrors: Vec<String>,
    seq: u64,
    secret: &[u8; 32],
) -> Result<SignedCatalog, Error> {
    let scratch = tempfile::tempdir()?;
    let path = scratch.path().join("catalog.sqlite");
    let catalog = write_snapshot(&path, entries)?;
    let snapshot = std::fs::read(&path)?;
    if ContentId::of(&snapshot) != catalog {
        return Err(Error::Invalid(
            "snapshot changed after it was written".into(),
        ));
    }
    let pointer = Pointer {
        v: 1,
        seq,
        catalog,
        stats: None,
        providers,
        mirrors,
    };
    let packet = encode_packet(&pointer, secret)?;
    Ok(SignedCatalog {
        pointer,
        packet,
        snapshot,
    })
}

/// [`sign_snapshot`], with the snapshot added to the node's store so the node serves it.
/// Sources and developer fixtures both go through here.
pub async fn sign_catalog(
    node: &Node,
    entries: &[Entry],
    providers: Vec<ContentId>,
    seq: u64,
    secret: &[u8; 32],
) -> Result<SignedCatalog, Error> {
    let signed = sign_snapshot(entries, providers, Vec::new(), seq, secret)?;
    if node.import_bytes(&signed.snapshot).await? != signed.pointer.catalog {
        return Err(Error::Invalid("snapshot changed while importing it".into()));
    }
    Ok(signed)
}

impl Client {
    /// A named, private key in this home. Never recreate the identity of an existing source.
    pub fn publisher_key(&self, alias: &str, create: bool) -> Result<std::path::PathBuf, Error> {
        tornad_core::validate_source_name(alias)?;
        if alias == crate::OFFICIAL_SOURCE || alias.starts_with('-') {
            return Err(Error::Invalid("choose a personal source name".into()));
        }
        let path = self
            .paths
            .config
            .join("publishers")
            .join(format!("{alias}.key"));
        let known = self.sources().into_iter().find(|s| s.name == alias);
        if !path.try_exists()? {
            if !create || known.is_some() {
                return Err(Error::Invalid(
                    "restore the original signing key or specify --key-file".into(),
                ));
            }
            crate::create_source_key(&path)?;
        }
        let key = ContentId::from_bytes(public_key(&crate::read_source_key(&path)?));
        if known.is_some_and(|s| s.public_key != key) {
            return Err(Error::Invalid("source uses another key".into()));
        }
        Ok(path)
    }
    /// Only publish_entries writes this marker, bound to its exact catalog.
    pub(crate) fn local_preview(
        &self,
        source: &crate::Source,
        catalog: ContentId,
    ) -> Option<String> {
        let path = self.paths.packet(source).with_extension("preview");
        let saved = std::fs::read_to_string(path).ok()?;
        saved
            .strip_prefix(&format!("{catalog}:"))
            .map(str::to_owned)
    }

    /// Whether this home publishes this source. Publishing writes the marker after the packet.
    pub(crate) fn publishes(&self, source: &Source) -> bool {
        let marker = self.paths.packet(source).with_extension("preview");
        marker.exists()
    }

    /// Everything this home publishes, except the releases that it does not share. `seed` offers
    /// it from the store, installed or not.
    pub(crate) fn published(&self, installed: &[Installed]) -> Result<HashSet<ContentId>, Error> {
        let mut published = HashSet::new();
        for source in self.sources() {
            // Another source keeps nothing here.
            if !self.publishes(&source) {
                continue;
            }
            let saved = self.saved_catalog(&source).map_err(|e| {
                let (problem, name) = (self.catalog_problem(&source, &e), &source.name);
                Error::Invalid(format!(
                    "{problem}, then remove the model. If you no longer publish there, run tornad source remove {name} first"
                ))
            })?;
            let Some((pointer, _, entries)) = saved else {
                continue;
            };
            if self.local_preview(&source, pointer.catalog).is_none() {
                continue;
            }
            for Entry { manifest, .. } in entries {
                let id = manifest.id()?;
                if !installed
                    .iter()
                    .any(|e| e.id == id && e.shared == Some(false))
                {
                    published.insert(id);
                    published.extend(manifest.files.iter().map(|file| file.hash));
                }
            }
        }
        Ok(published)
    }

    /// Share the configured signer without reopening its private key.
    pub fn invitation(&self, alias: &str) -> Result<crate::Invitation, Error> {
        let source = self.source(alias)?;
        let mut invite = crate::invite(alias, source.public_key)?;
        if let Some(pointer) = self.saved_pointer(source)?
            && let Some(fragment) = self.local_preview(source, pointer.catalog)
        {
            let url = format!("{}{fragment}", invite.url);
            if crate::parse_invite(&url).is_ok() {
                invite.preview = Some(url);
            }
        }
        Ok(invite)
    }

    /// Publish one current release per immediate model directory, under the source alias.
    /// No site account, HF metadata, or existing catalog is required. The source key and
    /// Tornad home must be kept outside the published tree.
    pub async fn publish_directory(
        &mut self,
        alias: &str,
        key_file: &Path,
        directory: &Path,
        default_license: Option<&str>,
        mut emit: impl FnMut(crate::Event),
    ) -> Result<SignedCatalog, Error> {
        use crate::mirror::{collect, metadata, readme_card, retain};
        use crate::{Event, Manifest};
        tornad_core::validate_source_name(alias)?;
        let root = directory.canonicalize()?;
        if key_file.canonicalize()?.starts_with(&root)
            || self.paths.data.canonicalize()?.starts_with(&root)
            || (self.paths.config.exists() && self.paths.config.canonicalize()?.starts_with(&root))
        {
            return Err(Error::Invalid(
                "keep the signing key and Tornad home outside the published directory".into(),
            ));
        }
        let secret = tornad_net::read_source_key(key_file)?;
        let key = ContentId::from_bytes(public_key(&secret));
        crate::invite(alias, key)?;
        if self
            .sources()
            .iter()
            .any(|s| s.name == alias && (s.public_key != key || !s.enabled))
        {
            return Err(Error::Invalid(format!(
                "{alias} is disabled or trusts a different key"
            )));
        }
        let mut directories = Vec::new();
        for entry in std::fs::read_dir(&root)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && !entry.file_name().to_string_lossy().starts_with('.')
            {
                directories.push(entry.path());
            }
        }
        directories.sort();
        if directories.is_empty() {
            return Err(Error::Invalid(
                "expected a folder with one subdirectory per model".into(),
            ));
        }
        let node = Node::restricted(&self.paths.node(), self.local_only).await?;
        let result = async {
            let provider = node.id().parse()?;
            let mut entries = Vec::new();
            for dir in directories {
                let name = format!(
                    "{alias}/{}",
                    dir.file_name().unwrap_or_default().to_string_lossy()
                );
                let model = name.parse()?;
                let (kept, refused) = collect(&dir)?;
                for skip in refused {
                    emit(Event::Warning {
                        message: format!("{name}/{} skipped: {}", skip.path, skip.reason),
                    });
                }
                if kept.is_empty() {
                    return Err(Error::Invalid(format!("{name}: no supported files")));
                }
                let card = readme_card(&dir);
                let license = card
                    .license
                    .clone()
                    .or_else(|| default_license.map(str::to_string))
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| {
                        Error::Invalid(format!(
                            "{name}: set license in the README header or pass --license"
                        ))
                    })?;
                let mut files = Vec::new();
                for (relative, file) in kept {
                    if file.metadata()?.len() == 32 && std::fs::read(&file)? == secret {
                        return Err(Error::Invalid("signing key found among model files".into()));
                    }
                    files.push(retain(&node, &relative, &file).await?);
                }
                let manifest = Manifest {
                    v: 1,
                    name: model,
                    version: crate::publish::content_version(&files),
                    license,
                    files,
                    description: String::new(),
                    upstream: None,
                };
                let entry = Entry {
                    providers: vec![provider],
                    metadata: Some(metadata(&manifest, card)),
                    manifest,
                    published: 0,
                };
                entry.validate()?;
                // Bare content-id downloads need the manifest as well as the actual files.
                node.import_bytes(&entry.manifest.bytes()?).await?;
                entries.push(entry);
                emit(Event::Finished { name });
            }
            Ok::<_, Error>(entries)
        }
        .await;
        let shutdown = node.shutdown().await;
        let entries = result?;
        shutdown?;
        self.publish_entries(alias, &secret, &entries, &[]).await
    }

    /// Sign a catalog of the mirrored models in `report` and announce it on the DHT.
    /// See [`publish_entries`](Self::publish_entries).
    pub async fn publish_source(
        &mut self,
        alias: &str,
        secret: &[u8; 32],
        report: &Path,
        providers: &[ContentId],
    ) -> Result<SignedCatalog, Error> {
        let entries = crate::mirror::report_entries(report)?;
        self.publish_entries(alias, secret, &entries, providers)
            .await
    }
    /// Sign a catalog of `entries` and announce it on the DHT.
    ///
    /// The source is added to this home under `alias` if needed, and the catalog is activated
    /// here before it is announced, so the accepted sequence is on disk first and `seed` from
    /// this home serves the catalog and keeps announcing it. `providers` serve the catalog
    /// itself, this node by default; each entry names who serves its model.
    pub async fn publish_entries(
        &mut self,
        alias: &str,
        secret: &[u8; 32],
        entries: &[Entry],
        providers: &[ContentId],
    ) -> Result<SignedCatalog, Error> {
        let last = self.trusted_seq(alias, secret)?;
        let node = Node::restricted(&self.paths.node(), self.local_only).await?;
        let result = async {
            let providers = match providers {
                [] => vec![node.id().parse()?],
                list => list.to_vec(),
            };
            let seq = next_seq(now_us()?, last);
            let signed = sign_catalog(&node, entries, providers, seq, secret).await?;
            self.import_snapshot(alias, &signed.packet, &signed.snapshot)?;
            let path = self
                .paths
                .packet(self.source(alias)?)
                .with_extension("preview");
            let fragment = crate::invitation::preview(entries, seq, secret)?;
            tornad_catalog::atomic_write(
                &path,
                format!("{}:{fragment}", signed.pointer.catalog).as_bytes(),
            )?;
            Ok::<_, Error>(signed)
        }
        .await;
        let shutdown = node.shutdown().await;
        let signed = result?;
        shutdown?;
        self.announce(alias).await?;
        Ok(signed)
    }
    /// Sign a catalog of `entries` served over HTTPS by `mirrors`, and announce it, without a
    /// peer-to-peer node. The snapshot is saved as `<catalog hash>.sqlite` in the catalog
    /// directory; the mirrors must serve that directory's files under their hash.
    pub async fn publish_index(
        &mut self,
        alias: &str,
        secret: &[u8; 32],
        entries: &[Entry],
        mirrors: &[String],
    ) -> Result<SignedCatalog, Error> {
        let last = self.trusted_seq(alias, secret)?;
        let seq = next_seq(now_us()?, last);
        let signed = sign_snapshot(entries, Vec::new(), mirrors.to_vec(), seq, secret)?;
        self.import_snapshot(alias, &signed.packet, &signed.snapshot)?;
        self.announce(alias).await?;
        Ok(signed)
    }
    /// Announce the saved pointer of `alias` again; pkarr records expire without it.
    pub async fn announce(&self, alias: &str) -> Result<(), Error> {
        if self.local_only {
            return Ok(());
        }
        let source = self.source(alias)?;
        let packet = std::fs::read(self.paths.packet(source))?;
        SourceDiscovery::new()?
            .republish(&packet, source.public_key)
            .await
            .map_err(|e| {
                Error::Invalid(format!(
                    "catalog saved but not announced ({e}); announce it again later"
                ))
            })
    }
    /// The last accepted sequence of `alias`, adding the source for `secret` if needed.
    fn trusted_seq(&mut self, alias: &str, secret: &[u8; 32]) -> Result<Option<u64>, Error> {
        if *secret == FIXTURE_SECRET {
            return Err(Error::Invalid(
                "this is the public fixture key; create a real one with tornad source keygen"
                    .into(),
            ));
        }
        let key = ContentId::from_bytes(public_key(secret));
        match self.config.sources.iter().find(|s| s.name == alias) {
            Some(source) if source.public_key != key => {
                return Err(Error::Invalid(format!(
                    "source {alias} trusts another key; choose another alias"
                )));
            }
            Some(_) => {}
            None => self.add_source(Source {
                name: alias.into(),
                public_key: key,
                enabled: true,
                priority: 100,
            })?,
        }
        Ok(self.saved_pointer(self.source(alias)?)?.map(|p| p.seq))
    }
}

fn now_us() -> Result<u64, Error> {
    let elapsed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|_| Error::Invalid("system clock is before 1970".into()))?;
    u64::try_from(elapsed.as_micros()).map_err(|_| Error::Invalid("system clock overflow".into()))
}
