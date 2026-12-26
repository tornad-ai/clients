use crate::{
    Client, ContentId, Entry, Error, Event, Installed, Manifest, ModelRef, Pointer, Source,
};
use std::collections::{BTreeSet, HashSet};
use std::{
    future::Future,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tornad_net::{Node, SourceDiscovery};

impl Client {
    /// Observe subsequent browser uploads. Slow consumers may miss samples.
    pub fn observe_browser(&mut self) -> tokio::sync::mpsc::Receiver<crate::BrowserStats> {
        let (tx, rx) = tokio::sync::mpsc::channel(32);
        self.browser_stats = Some(tx);
        rx
    }

    /// Serve verified shared downloads and this home's publications until cancellation.
    /// Selectors can narrow installations. Explicitly excluded content IDs remain private.
    /// A `tornad mirror` report adds its manifests, so peers can resolve the mirrored ids.
    pub async fn seed(
        &self,
        selectors: &[String],
        report: Option<&Path>,
        until: impl Future<Output = ()>,
        emit: impl FnMut(Event),
    ) -> Result<(), Error> {
        self.seed_with_discovery(selectors, report, false, until, emit)
            .await
    }

    /// Like [Self::seed], optionally consenting to public endpoint listings in indexer reports.
    pub async fn seed_with_discovery(
        &self,
        selectors: &[String],
        report: Option<&Path>,
        discoverable: bool,
        until: impl Future<Output = ()>,
        mut emit: impl FnMut(Event),
    ) -> Result<(), Error> {
        let installed = self.list()?;
        let excluded: HashSet<_> = installed
            .iter()
            .filter(|e| e.shared == Some(false))
            .map(|e| e.id)
            .collect();
        let mut selected = Vec::new();
        if selectors.is_empty() {
            selected = installed
                .iter()
                .filter(|e| e.shared == Some(true) && !excluded.contains(&e.id))
                .cloned()
                .collect();
        } else {
            for reference in selectors {
                let selector: ModelRef = reference.parse()?;
                let matches: Vec<_> = installed
                    .iter()
                    .filter(|e| match &selector {
                        ModelRef::Id(id) => e.id == *id,
                        ModelRef::Prefix(prefix) => e.id.to_string().starts_with(prefix),
                        ModelRef::Name(name, version) => {
                            e.manifest.name.key() == name.key()
                                && version.as_ref().is_none_or(|v| e.manifest.version == *v)
                        }
                    })
                    .collect();
                if matches.len() != 1 {
                    return Err(Error::Invalid(format!(
                        "{reference} must identify one installed model"
                    )));
                }
                if excluded.contains(&matches[0].id) {
                    return Err(Error::Invalid(format!(
                        "{reference} is private. Use get --seed to share it."
                    )));
                }
                selected.push(matches[0].clone());
            }
        }
        // A damaged setting shows at once, not after minutes of reading.
        let limit = self.paths.upload_limit()?;
        // Shutdown must also interrupt verification of multi-GB exports and relay startup.
        tokio::pin!(until);
        let check = async {
            let (mut intact, mut damaged, mut edited) = (Vec::new(), Vec::new(), Vec::new());
            for entry in selected {
                let damage = match self.check_installed(&entry, &installed).await {
                    Err(e) if !selectors.is_empty() => return Err(e),
                    checked => checked.err(),
                };
                // The store can link to another file than the installed one, when someone
                // changed it and then put the original back.
                edited.extend(self.edited(entry.present(), None).await);
                match damage {
                    None => intact.push(entry),
                    // One damaged model must not stop the others.
                    Some(e) => damaged.push((entry.id, e)),
                }
            }
            Ok((intact, damaged, edited))
        };
        let (intact, mut damaged, edited) = tokio::select! {
            biased;
            () = &mut until => return Ok(()),
            checked = check => checked?,
        };
        // Other models, mirrors and publications can have the same files. The store forgets
        // them, which it can only do while it is closed, and takes those of an intact model.
        // That also replaces a link which could not be deleted here.
        Node::forget_links(&self.paths.node(), &edited).await?;
        let node = Node::seeder_with(
            &self.paths.node(),
            self.local_only,
            self.browser_stats.clone(),
            limit,
        )
        .await?;
        let service = async {
            let mut allowed = SharedSet::default();
            for entry in intact {
                match keep(&node, &entry).await {
                    Ok(()) => allowed.add_installed(&entry),
                    Err(e) if !selectors.is_empty() => return Err(e),
                    Err(e) => damaged.push((entry.id, e)),
                }
            }
            if let Some(report) = report {
                for entry in super::mirror::report_entries(report)? {
                    if !excluded.contains(&entry.manifest.id()?) {
                        allowed
                            .add_mirror(&node, &entry.manifest, &mut emit)
                            .await?;
                    }
                }
            }
            let mut packets = Vec::new();
            let mut targets = Vec::new();
            for source in self.sources().into_iter().filter(|s| s.enabled) {
                let saved = self.import_catalog(&node, &source).await;
                let saved = saved.unwrap_or_else(|e| {
                    emit(Event::Warning {
                        message: self.catalog_problem(&source, &e),
                    });
                    None
                });
                if let Some((pointer, entries)) = saved {
                    packets.push((
                        source.public_key,
                        std::fs::read(self.paths.packet(&source))?,
                    ));
                    allowed.hashes.insert(pointer.catalog);
                    // A remote catalog cannot grant access to local files. Only a
                    // locally signed publication with this exact snapshot can do so.
                    let published_here = self.local_preview(&source, pointer.catalog).is_some();
                    let published = Duration::from_micros(pointer.seq);
                    let published = SystemTime::UNIX_EPOCH.checked_add(published);
                    let mut catalog = BTreeSet::new();
                    for entry in entries {
                        let id = entry.manifest.id()?;
                        catalog.insert(id);
                        if published_here
                            && !excluded.contains(&id)
                            && !allowed.versions.contains(&id)
                        {
                            let manifest = &entry.manifest;
                            if self.edited(&manifest.files, published).await.is_empty() {
                                allowed.add_mirror(&node, manifest, &mut emit).await?;
                            } else {
                                emit(Event::Warning {
                                    message: format!(
                                        "{}: a file changed after it was published, skipping release; publish again",
                                        manifest.name
                                    ),
                                });
                            }
                        }
                    }
                    targets.extend(super::report::Target::new(
                        &pointer,
                        &catalog,
                        &allowed.versions,
                    ));
                }
            }
            // A damaged folder matters only when nothing else here holds the model.
            for (id, e) in &damaged {
                if !allowed.versions.contains(id) {
                    emit(Event::Warning {
                        message: format!("Not shared: {e}"),
                    });
                }
            }
            node.share(allowed.hashes)?;
            if !self.local_only {
                node.online().await;
            }
            emit(Event::Serving {
                id: node.id(),
                address: node.address()?,
            });
            let discovery = if self.local_only {
                None
            } else {
                Some(SourceDiscovery::new()?)
            };
            let mut interval = tokio::time::interval(Duration::from_secs(30 * 60));
            // Indexers count a seeder seen in the last 10 minutes.
            let mut reports = tokio::time::interval(Duration::from_secs(5 * 60));
            let http = if self.local_only || targets.is_empty() {
                None
            } else {
                Some(super::publish::http()?)
            };
            loop {
                tokio::select! {
                    _ = reports.tick(), if http.is_some() => {
                        let Some(http) = &http else { continue };
                        let ts = now_ms();
                        for target in &mut targets {
                            if let Err(e) = target.report(&node, http, ts, discoverable).await {
                                emit(Event::Warning { message: e.to_string() });
                            }
                        }
                    }
                    _ = interval.tick() => {
                        if let Some(discovery) = &discovery {
                            for (key, bytes) in &packets {
                                if let Err(e) = discovery.republish(bytes, *key).await {
                                    emit(Event::Warning { message: e.to_string() });
                                }
                            }
                        }
                    }
                }
            }
        };
        let result: Result<(), Error> = tokio::select! {
            biased;
            () = &mut until => Ok(()),
            result = service => result,
        };
        let shutdown = node.shutdown().await;
        result?;
        shutdown?;
        Ok(())
    }

    /// What an unreadable catalog stops, and how to get it back. Models installed from it stay
    /// shared: only a publication needs the catalog that lists it.
    pub(crate) fn catalog_problem(&self, source: &Source, e: &Error) -> String {
        let (name, packet) = (&source.name, self.paths.packet(source));
        let (effect, repair) = if self.publishes(source) {
            (", so what you publish there is not shared", "publish again")
        } else {
            ("", "update this source")
        };
        // Both read the saved packet first, to refuse an older catalog.
        let first = match self.saved_pointer(source) {
            Ok(_) => String::new(),
            Err(_) => format!("delete {}, then ", packet.display()),
        };
        format!("{name}: saved catalog unreadable ({e}){effect}; {first}{repair}")
    }

    /// The saved snapshot of `source`, if any, and the versions it lists.
    pub(crate) fn saved_catalog(
        &self,
        source: &Source,
    ) -> Result<Option<(Pointer, PathBuf, Vec<Entry>)>, Error> {
        let Some(pointer) = self.saved_pointer(source)? else {
            if self.publishes(source) {
                let packet = self.paths.packet(source);
                return Err(Error::Invalid(format!("missing {}", packet.display())));
            }
            return Ok(None);
        };
        let snapshot = self
            .paths
            .snapshots()
            .join(format!("{}.sqlite", pointer.catalog));
        let entries = tornad_catalog::Catalog::open(&snapshot)?.entries()?;
        Ok(Some((pointer, snapshot, entries)))
    }
    /// Put this snapshot in the store.
    async fn import_catalog(
        &self,
        node: &Node,
        source: &Source,
    ) -> Result<Option<(Pointer, Vec<Entry>)>, Error> {
        // The store's own error for a missing file names nothing, so list it first.
        let Some((pointer, snapshot, entries)) = self.saved_catalog(source)? else {
            return Ok(None);
        };
        node.import_file(&snapshot, pointer.catalog).await?;
        Ok(Some((pointer, entries)))
    }
}

/// Have the store offer the files of an intact installation, which were just checked. Keep the
/// stable reference when present; rebuild a missing cache with a link, never another copy.
async fn keep(node: &Node, entry: &Installed) -> Result<(), Error> {
    node.import_bytes(&entry.manifest.bytes()?).await?;
    for file in entry.present() {
        if node.fetch(file.hash, &[], file.size, |_| {}).await.is_err() {
            let path = entry.path.join(&file.path);
            node.retain_file(&path, file.hash).await.map_err(|e| {
                let (name, path) = (&entry.manifest.name, path.display());
                Error::Invalid(format!("{name}: the store cannot use {path} ({e})"))
            })?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct SharedSet {
    /// Complete here. Only these are reported: an indexer counts a seeder, and sends readers to
    /// it, for a whole version.
    versions: BTreeSet<ContentId>,
    hashes: HashSet<ContentId>,
}

impl SharedSet {
    fn add(&mut self, id: ContentId, manifest: &Manifest) {
        self.versions.insert(id);
        self.hashes.insert(id);
        self.hashes
            .extend(manifest.files.iter().map(|file| file.hash));
    }
    fn add_installed(&mut self, entry: &Installed) {
        if entry.files.is_none() {
            return self.add(entry.id, &entry.manifest);
        }
        self.hashes.insert(entry.id);
        self.hashes.extend(entry.present().map(|file| file.hash));
    }

    // Mirrors store the files first. Authorize the manifest and its files only
    // when the complete version exists locally.
    async fn add_mirror(
        &mut self,
        node: &Node,
        manifest: &Manifest,
        emit: &mut impl FnMut(Event),
    ) -> Result<(), Error> {
        for file in &manifest.files {
            if node.fetch(file.hash, &[], file.size, |_| {}).await.is_err() {
                emit(Event::Warning {
                    message: format!(
                        "{}: {} is unavailable, skipping release",
                        manifest.name, file.path
                    ),
                });
                return Ok(());
            }
        }
        let id = node.import_bytes(&manifest.bytes()?).await?;
        self.add(id, manifest);
        Ok(())
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_model_is_reported() {
        let files = ["a", "b"].map(|path| crate::ModelFile {
            path: path.into(),
            size: 1,
            hash: ContentId::of(path.as_bytes()),
        });
        let manifest = Manifest {
            v: 1,
            name: "Demo/Model".parse().unwrap(),
            version: "1".into(),
            license: "MIT".into(),
            description: String::new(),
            files: files.to_vec(),
            upstream: None,
        };
        let mut entry = Installed {
            id: manifest.id().unwrap(),
            manifest,
            path: PathBuf::new(),
            managed: true,
            shared: Some(true),
            files: Some(vec!["b".into()]),
        };
        let mut shared = SharedSet::default();
        shared.add_installed(&entry);
        assert!(shared.versions.is_empty());
        assert_eq!(shared.hashes, HashSet::from([entry.id, files[1].hash]));
        entry.files = None;
        shared.add_installed(&entry);
        assert_eq!(shared.versions, BTreeSet::from([entry.id]));
        assert!(shared.hashes.contains(&files[0].hash));
    }
}
