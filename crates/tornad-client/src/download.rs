use crate::{Client, ContentId, Error, Event, Manifest, ModelFile, ModelRef, selection};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    future::Future,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tornad_catalog::atomic_write;
use tornad_net::{FileState, Node, check_space, file_state, hash_file};

/// One completed model installation. Registry entries never include partial downloads.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Installed {
    /// Immutable content identity.
    pub id: ContentId,
    /// Validated manifest.
    pub manifest: Manifest,
    /// Absolute directory containing the exported files.
    pub path: PathBuf,
    /// Whether tornad owns the directory and may remove it.
    pub managed: bool,
    /// Eligible for seeding. An absent value is a legacy installation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub shared: Option<bool>,
    /// Paths of the installed files, in manifest order. Absent when all of them are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub files: Option<Vec<String>>,
}

impl Installed {
    /// The files that are installed, which can be a part of the manifest.
    pub fn present(&self) -> impl Iterator<Item = &ModelFile> {
        let paths = self.files.as_ref();
        let paths: Option<HashSet<_>> = paths.map(|paths| paths.iter().collect());
        self.manifest.files.iter().filter(move |file| {
            paths
                .as_ref()
                .is_none_or(|paths| paths.contains(&file.path))
        })
    }
}

/// Settings for one verified installation.
#[derive(Default)]
pub struct DownloadOptions<'a> {
    /// Restrict name resolution to this source.
    pub only: Option<&'a str>,
    /// Additional direct peers for this transfer.
    pub from: &'a [String],
    /// Optional user-owned destination.
    pub output: Option<&'a Path>,
    /// Paths to get, or patterns with `*` and `?`. They add to an installation. Without any,
    /// an installation keeps the files it has, and a new one gets them all.
    pub files: Option<&'a [String]>,
    /// Override this content ID's sharing preference. New downloads default to shared.
    pub shared: Option<bool>,
}

fn choose_sharing(installed: &[Installed], id: ContentId, requested: Option<bool>) -> bool {
    requested.unwrap_or_else(|| {
        !installed
            .iter()
            .any(|e| e.id == id && e.shared == Some(false))
    })
}

// Multiple exports of the same model use one content-addressed cache.
fn set_sharing(installed: &mut [Installed], id: ContentId, shared: bool) -> bool {
    let mut changed = false;
    for entry in installed
        .iter_mut()
        .filter(|e| e.id == id && e.shared != Some(shared))
    {
        entry.shared = Some(shared);
        changed = true;
    }
    changed
}

impl crate::Paths {
    fn registry_path(&self) -> PathBuf {
        self.data.join("installed.json")
    }
    /// Read the last atomically published registry without interrupting the
    /// active seeder. As with any snapshot, files can change after the read.
    pub fn installed(&self) -> Result<Vec<Installed>, Error> {
        match std::fs::read(self.registry_path()) {
            Ok(bytes) => {
                let mut entries: Vec<Installed> = serde_json::from_slice(&bytes)?;
                for e in &entries {
                    if e.manifest.id()? != e.id {
                        return Err(Error::Invalid(
                            "installation registry contains an identity mismatch".into(),
                        ));
                    }
                }
                self.read_selections(&mut entries)?;
                Ok(entries)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }
}

impl Client {
    /// Enumerate completed local installations.
    pub fn list(&self) -> Result<Vec<Installed>, Error> {
        self.paths.installed()
    }

    /// Update all exports of a model without reopening its files or touching other versions.
    pub fn set_model_sharing(&self, id: ContentId, on: bool) -> Result<(), Error> {
        let mut installed = self.list()?;
        if !installed.iter().any(|entry| entry.id == id) {
            return Err(not_installed());
        }
        if set_sharing(&mut installed, id, on) {
            self.save_installed(&installed)?;
        }
        Ok(())
    }

    fn save_installed(&self, entries: &[Installed]) -> Result<(), Error> {
        // First, so that nobody ever reads a new incomplete model as a complete one.
        self.paths.write_selections(entries)?;
        let entries: Vec<_> = entries
            .iter()
            .cloned()
            .map(|entry| Installed {
                files: None,
                ..entry
            })
            .collect();
        atomic_write(
            &self.paths.registry_path(),
            &serde_json::to_vec_pretty(&entries)?,
        )?;
        Ok(())
    }
    /// Download, verify and atomically export a model. Existing files are never overwritten.
    pub async fn get(
        &self,
        reference: &str,
        only: Option<&str>,
        from: &[String],
        output: Option<&Path>,
        emit: impl FnMut(Event),
    ) -> Result<Installed, Error> {
        self.get_until(reference, only, from, output, std::future::pending(), emit)
            .await
    }
    /// [`get`](Self::get) that stops with [`Error::Cancelled`] once `until` completes.
    pub async fn get_until(
        &self,
        reference: &str,
        only: Option<&str>,
        from: &[String],
        output: Option<&Path>,
        until: impl Future<Output = ()>,
        emit: impl FnMut(Event),
    ) -> Result<Installed, Error> {
        self.download(
            reference,
            DownloadOptions {
                only,
                from,
                output,
                files: None,
                shared: None,
            },
            until,
            emit,
        )
        .await
    }

    /// Download, complete or recheck an installation and commit its sharing choice in the same
    /// registry write.
    pub async fn download(
        &self,
        reference: &str,
        options: DownloadOptions<'_>,
        until: impl Future<Output = ()>,
        mut emit: impl FnMut(Event),
    ) -> Result<Installed, Error> {
        let DownloadOptions {
            only,
            from,
            output,
            files,
            shared,
        } = options;
        let selector: ModelRef = reference.parse()?;
        let resolved = self.info(reference, only).map(|detail| detail.0);
        let (id, source, mut known, mut providers) = match resolved {
            Ok(hit) => (
                hit.id,
                Some(hit.source),
                Some(hit.entry.manifest),
                hit.entry
                    .providers
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
            ),
            Err(Error::Domain(tornad_core::Error::NotFound)) => match selector {
                ModelRef::Id(id) if only.is_none() => (id, None, None, vec![]),
                _ => return Err(tornad_core::Error::NotFound.into()),
            },
            Err(e) => return Err(e),
        };
        providers.extend_from_slice(from);
        let mut installed = self.list()?;
        let shared = choose_sharing(&installed, id, shared);
        let destination = output.map(std::path::absolute).transpose()?;
        tokio::pin!(until);
        let current = installed
            .iter()
            .position(|e| e.id == id && destination.as_ref().is_none_or(|path| path == &e.path));
        if let Some(index) = current {
            let entry = &installed[index];
            let missing = missing_files(&entry.manifest, files, Some(entry))?;
            tokio::select! {
                checked = self.check_installed(entry, &installed) => checked?,
                () = &mut until => return Err(Error::Cancelled),
            }
            if missing.is_empty() {
                if set_sharing(&mut installed, id, shared) {
                    self.save_installed(&installed)?;
                }
                return Ok(installed[index].clone());
            }
            known = Some(entry.manifest.clone());
        }
        let mut node = Node::restricted(&self.paths.node(), self.local_only).await?;
        let prepare = async {
            if !self.local_only
                && from.is_empty()
                && let Some(alias) = source.as_deref()
                && let Ok(source) = self.source(alias)
                && let Ok(Some(pointer)) = self.saved_pointer(source)
                && let Some(url) = super::report::report_url(&pointer)
                && let Some(hints) = super::report::hints(&url, id).await
            {
                for peer in hints {
                    if !providers.contains(&peer) {
                        providers.push(peer);
                    }
                }
            }
            let manifest = match known {
                Some(m) => {
                    if node.import_bytes(&m.bytes()?).await? != id {
                        return Err(Error::Invalid("catalog manifest identity changed".into()));
                    }
                    m
                }
                None => {
                    emit(Event::Started {
                        name: "manifest".into(),
                        size: 16 * 1024 * 1024,
                    });
                    node.fetch(id, &providers, 16 * 1024 * 1024, |event| {
                        super::transfer::forward(event, "manifest", &mut emit)
                    })
                    .await?;
                    emit(Event::Finished {
                        name: "manifest".into(),
                    });
                    let bytes = node.read(id, 16 * 1024 * 1024).await?;
                    let m = Manifest::parse(&bytes)?;
                    if m.id()? != id || m.bytes()? != bytes {
                        return Err(Error::Invalid(
                            "downloaded manifest is not canonical or has the wrong identity".into(),
                        ));
                    }
                    m
                }
            };
            let missing = missing_files(&manifest, files, current.map(|index| &installed[index]))?;
            let edited = self.edited(&missing, None).await;
            Ok::<_, Error>((manifest, missing, edited))
        };
        let prepared = tokio::select! {
            prepared = prepare => prepared,
            () = &mut until => Err(Error::Cancelled),
        };
        let (manifest, missing, edited) = match prepared {
            Ok(prepared) => prepared,
            Err(e) => {
                let _ = node.shutdown().await;
                return Err(e);
            }
        };
        if !edited.is_empty() {
            // Another version has these files, and someone changed them there. Get them again.
            node.shutdown().await?;
            let stuck = Node::forget_links(&self.paths.node(), &edited).await?;
            if let Some((link, e)) = stuck.first() {
                let link = link.display();
                return Err(Error::Invalid(format!("cannot replace {link} ({e})")));
            }
            node = Node::restricted(&self.paths.node(), self.local_only).await?;
        }
        let work = async {
            let mut there = HashSet::new();
            let destination = match current {
                Some(index) => {
                    let folder = installed[index].path.clone();
                    there = self.already_there(&folder, &missing).await?;
                    folder
                }
                None => self.destination(&manifest, id, output, &installed)?,
            };
            if current.is_none() && destination.try_exists()? {
                return Err(Error::Invalid(format!(
                    "destination {} already exists; select a new directory",
                    destination.display()
                )));
            }
            let mut missing = missing;
            missing.retain(|file| !there.contains(&file.path));
            self.check_space(&node, &manifest, &missing).await?;
            let parent = destination
                .parent()
                .ok_or_else(|| Error::Invalid("output needs a parent directory".into()))?;
            // Download into the store first, so a stopped or failed get leaves no directory.
            super::transfer::download_files(&node, &missing, &providers, &mut emit).await?;
            std::fs::create_dir_all(parent)?;
            let mut staging = tempfile::Builder::new();
            staging.prefix(".tornad-");
            // A move needs one volume, and an installed folder can be a link to another one.
            let staging = staging.tempdir_in(match current {
                Some(_) => &destination,
                None => parent,
            })?;
            for file in &missing {
                let path = staging.path().join(&file.path);
                node.export(file.hash, &path).await?;
                // Bao already authenticated bytes in the store; only the declared size needs checking.
                if std::fs::metadata(&path)?.len() != file.size {
                    return Err(Error::Invalid(format!("wrong file size: {}", file.path)));
                }
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&path)?
                    .sync_all()?;
            }
            // Files become visible only after all of them are verified. Nothing waits from here
            // on, so a stop leaves the folder and the registry as they were, or both changed.
            let managed = if let Some(index) = current {
                let targets = missing.iter().map(|file| destination.join(&file.path));
                for target in targets.clone() {
                    if occupied(&destination, &target)? {
                        return Err(Error::Invalid(format!(
                            "{} was created during the download; move it away, then get the model again",
                            target.display()
                        )));
                    }
                }
                for (file, target) in missing.iter().zip(targets) {
                    if let Some(folder) = target.parent() {
                        std::fs::create_dir_all(folder)?;
                    }
                    std::fs::rename(staging.path().join(&file.path), target)?;
                }
                there.extend(installed[index].present().map(|file| file.path.clone()));
                installed[index].managed
            } else {
                if destination.try_exists()? {
                    return Err(Error::Invalid(
                        "destination was created during the download; choose another output".into(),
                    ));
                }
                std::fs::rename(staging.path(), &destination)?;
                output.is_none()
            };
            there.extend(missing.into_iter().map(|file| file.path));
            let entry = Installed {
                id,
                files: selection::record(&manifest, &there),
                manifest,
                path: destination,
                managed,
                shared: Some(shared),
            };
            set_sharing(&mut installed, id, shared);
            if let Some(index) = current {
                // In its place: a version can be in several folders, and the first one counts.
                installed[index] = entry.clone();
            } else {
                installed.retain(|e| e.id != id || e.path != entry.path);
                installed.push(entry.clone());
            }
            self.save_installed(&installed)?;
            // The model is installed. A mark that stays only lets `remove` free the file.
            let _ = Node::claim(&self.paths.node(), entry.present().map(|file| file.hash));
            Ok::<_, Error>(entry)
        };
        // Dropping the work mid-transfer is safe: verified bytes are tagged and the staging
        // directory removes itself.
        let result = tokio::select! {
            result = work => result,
            () = until => Err(Error::Cancelled),
        };
        let shutdown = node.shutdown().await;
        let entry = result?;
        shutdown?;
        Ok(entry)
    }
    /// Refuse a download that would fill the disk. Files already complete in the store cost
    /// nothing more: the export links them instead of copying.
    async fn check_space(
        &self,
        node: &Node,
        manifest: &Manifest,
        files: &[ModelFile],
    ) -> Result<(), Error> {
        let mut needed = 0;
        for file in files {
            if !node.has(file.hash).await? {
                needed += file.size;
            }
        }
        if needed == 0 {
            return Ok(());
        }
        let checked = check_space(&self.paths.node(), needed);
        checked.map_err(|e| Error::Invalid(format!("{}: {e}", manifest.name)))
    }
    fn destination(
        &self,
        manifest: &Manifest,
        id: ContentId,
        output: Option<&Path>,
        installed: &[Installed],
    ) -> Result<PathBuf, Error> {
        if let Some(path) = output {
            return Ok(std::path::absolute(path)?);
        }
        let root = std::path::absolute(self.paths.data.join("models"))?;
        let candidate = root.join(super::layout::relative(manifest, id, false));
        let collision = candidate.try_exists()?
            || installed.iter().any(|entry| {
                entry
                    .path
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&candidate.to_string_lossy())
            });
        Ok(if collision {
            root.join(super::layout::relative(manifest, id, true))
        } else {
            candidate
        })
    }
    /// Remove an installed model, or what a stopped download left, and free the stored files
    /// that no other installation uses and that this home does not publish. Explicit -o
    /// directories are retained.
    pub async fn remove(&self, reference: &str) -> Result<Removed, Error> {
        let selector: ModelRef = reference.parse()?;
        let entries = self.list()?;
        let published = self.published(&entries)?;
        let matched: Vec<_> = entries
            .iter()
            .filter(|e| match &selector {
                ModelRef::Id(id) => e.id == *id,
                ModelRef::Prefix(p) => e.id.to_string().starts_with(p),
                ModelRef::Name(name, version) => {
                    e.manifest.name.key() == name.key()
                        && version.as_ref().is_none_or(|v| e.manifest.version == *v)
                }
            })
            .cloned()
            .collect();
        let ids: std::collections::BTreeSet<_> = matched.iter().map(|e| e.id).collect();
        if ids.len() > 1 {
            return Err(Error::Invalid(
                "multiple installed versions match; remove a complete content id".into(),
            ));
        }
        let keep: Vec<_> = entries
            .into_iter()
            .filter(|e| !ids.contains(&e.id))
            .collect();
        let (id, manifest) = match matched.first() {
            Some(entry) => (entry.id, entry.manifest.clone()),
            None => {
                match self.info(reference, None) {
                    Ok(detail) => (detail.0.id, detail.0.entry.manifest),
                    Err(Error::Domain(tornad_core::Error::NotFound)) => match selector {
                        // A hash-only download: its manifest is in the store, if anywhere.
                        ModelRef::Id(id) => (id, self.stored_manifest(id).await?),
                        _ => return Err(not_installed()),
                    },
                    Err(e) => return Err(e),
                }
            }
        };
        let doomed = self.unused(id, &manifest, &matched, &keep, &published);
        let node = self.paths.node();
        let before = fs4::available_space(&node).unwrap_or(0);
        for entry in &matched {
            if entry.managed {
                let root = std::path::absolute(self.paths.data.join("models"))?;
                let paths = [
                    root.join(super::layout::relative(&entry.manifest, entry.id, false)),
                    root.join(super::layout::relative(&entry.manifest, entry.id, true)),
                    root.join(entry.id.to_string()), // installations from the original phase 1
                ];
                if !paths.contains(&entry.path) {
                    return Err(Error::Invalid(
                        "managed installation path does not match its manifest".into(),
                    ));
                }
                if entry.path.try_exists()? {
                    std::fs::remove_dir_all(&entry.path)?;
                }
                prune_empty(&entry.path, &root);
            }
        }
        if !matched.is_empty() {
            self.save_installed(&keep)?;
        }
        if node.join("blobs").exists() {
            Node::purge(&node, &doomed).await?;
        }
        let after = fs4::available_space(&node).unwrap_or(0);
        Ok(Removed {
            models: matched,
            freed: after.saturating_sub(before),
        })
    }
    /// Free what a stopped download of this version left. Its installed files stay.
    pub async fn discard(&self, id: ContentId) -> Result<Removed, Error> {
        let installed = self.list()?;
        let published = self.published(&installed)?;
        let manifest = match installed.iter().find(|entry| entry.id == id) {
            Some(entry) => entry.manifest.clone(),
            None => match self.info(&id.share_id(), None) {
                Ok(detail) => detail.0.entry.manifest,
                Err(Error::Domain(tornad_core::Error::NotFound)) => {
                    self.stored_manifest(id).await?
                }
                Err(e) => return Err(e),
            },
        };
        let node = self.paths.node();
        let before = fs4::available_space(&node).unwrap_or(0);
        if node.join("blobs").exists() {
            let doomed = self.unused(id, &manifest, &[], &installed, &published);
            Node::purge(&node, &doomed).await?;
        }
        let after = fs4::available_space(&node).unwrap_or(0);
        Ok(Removed {
            models: Vec::new(),
            freed: after.saturating_sub(before),
        })
    }
    /// The stored parts of a version that nothing needs once `gone` is removed and `keep` stays.
    fn unused(
        &self,
        id: ContentId,
        manifest: &Manifest,
        gone: &[Installed],
        keep: &[Installed],
        published: &HashSet<ContentId>,
    ) -> Vec<ContentId> {
        let hashes = |entries: &[Installed]| {
            let mut hashes: HashSet<_> = entries.iter().map(|entry| entry.id).collect();
            for entry in entries {
                hashes.extend(entry.present().map(|file| file.hash));
            }
            hashes
        };
        let (gone, needed) = (hashes(gone), hashes(keep));
        let node = self.paths.node();
        let mut doomed: Vec<_> = std::iter::once(id)
            .chain(manifest.files.iter().map(|f| f.hash))
            .filter(|hash| !published.contains(hash) && !needed.contains(hash))
            // Not installed: only bytes a download left. The store can also keep a file for a
            // local folder that is shared (push, mirror), which nobody asked to touch.
            .filter(|hash| gone.contains(hash) || !Node::keeps(&node, *hash))
            .collect();
        doomed.sort();
        doomed.dedup();
        doomed
    }
}
/// The files to get for these patterns. Without any, a new installation gets them all, and one
/// that exists stays as it is.
fn missing_files(
    manifest: &Manifest,
    patterns: Option<&[String]>,
    current: Option<&Installed>,
) -> Result<Vec<ModelFile>, Error> {
    let mut files = match (patterns, current) {
        (Some(patterns), _) => selection::choose(manifest, patterns)?,
        (None, None) => manifest.files.clone(),
        (None, Some(_)) => Vec::new(),
    };
    if let Some(entry) = current {
        let present: HashSet<_> = entry.present().map(|file| &file.path).collect();
        files.retain(|file| !present.contains(&file.path));
    }
    Ok(files)
}
impl Client {
    /// The files that this folder has already, though no installation counts them: a crash came
    /// before the registry, or someone put them there. Others in their place are not replaced.
    async fn already_there(
        &self,
        folder: &Path,
        files: &[ModelFile],
    ) -> Result<HashSet<String>, Error> {
        let mut there = HashSet::new();
        for file in files {
            let path = folder.join(&file.path);
            if !occupied(folder, &path)? {
                continue;
            }
            let same = verify_directory(folder, std::iter::once(file), &self.proven).await;
            same.map_err(|_| {
                Error::Invalid(format!(
                    "{} is another file; move it away, then get the model again",
                    path.display()
                ))
            })?;
            there.insert(file.path.clone());
        }
        Ok(there)
    }
    async fn stored_manifest(&self, id: ContentId) -> Result<Manifest, Error> {
        if !self.paths.node().join("blobs").exists() {
            return Err(not_installed());
        }
        let node = Node::restricted(&self.paths.node(), true).await?;
        let manifest = async {
            if !node.has(id).await? {
                return Err(not_installed());
            }
            Ok(Manifest::parse(&node.read(id, 16 * 1024 * 1024).await?)?)
        }
        .await;
        node.shutdown().await?;
        manifest
    }
}
fn not_installed() -> Error {
    Error::Invalid("model is not installed; run tornad list".into())
}
/// Remove the now empty parents of `path`, up to but not including `root`.
fn prune_empty(path: &Path, root: &Path) {
    let mut dir = path.parent();
    while let Some(current) = dir {
        if current == root || !current.starts_with(root) || std::fs::remove_dir(current).is_err() {
            break;
        }
        dir = current.parent();
    }
}
/// What [`Client::remove`] did.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Removed {
    /// Registry entries removed; empty when only a stopped download was cleared.
    pub models: Vec<Installed>,
    /// Bytes the disk gained, as the volume reports it.
    pub freed: u64,
}
/// Files this client has read and found right, each as it was then. Studio keeps one client
/// open and restarts sharing after every change. Reading the whole library again would stop
/// sharing for about a second per gigabyte each time.
pub(crate) type Proven = std::sync::Mutex<HashSet<(ContentId, FileState)>>;
fn repair(entry: &Installed, installed: &[Installed], e: &Error) -> String {
    let label = |entry: &Installed| format!("{}@{}", entry.manifest.name, entry.manifest.version);
    let (name, path) = (&entry.manifest.name, entry.path.display());
    // Nothing says that the files are wrong.
    if let Error::Io(e) = e {
        return format!("{name} in {path} cannot be read ({e})");
    }
    // A folder deleted by hand can be used again. The last installation has it now.
    let last = installed.iter().rfind(|other| other.path == entry.path);
    if let Some(last) = last.filter(|last| last.id != entry.id) {
        let (mut old, mut new) = (label(entry), label(last));
        if old == new {
            (old, new) = (entry.id.share_id(), last.id.share_id());
        }
        return format!(
            "{old} is no longer in {path}: {new} is. Remove {old} if you do not need it"
        );
    }
    let (problem, fix) = if entry.path.exists() {
        (format!("damaged ({e})"), "Put the original file back")
    } else {
        (format!("not in {path}"), "Connect its drive or put it back")
    };
    // `remove` keeps a folder that its owner chose, and a download never writes in one.
    let place = if entry.managed || !entry.path.exists() {
        ""
    } else {
        " to a new folder"
    };
    // `remove` also deletes the good files, which can be the last ones anywhere.
    format!(
        "{name} is {problem}. {fix}, then restart sharing. If someone else shares it, you can also remove it and download it again{place}"
    )
}
/// Whether something is in the place of this file of a model. A link on the way there would
/// lead a download out of the folder, and sharing refuses it afterwards.
fn occupied(folder: &Path, target: &Path) -> Result<bool, Error> {
    let mut above: Vec<_> = target.ancestors().skip(1).collect();
    above.retain(|path| *path != folder && path.starts_with(folder));
    for path in above.into_iter().rev().chain([target]) {
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Ok(found) if path != target && !found.is_dir() => {
                return Err(Error::Invalid(format!(
                    "{} is not a folder; move it away, then get the model again",
                    path.display()
                )));
            }
            Ok(_) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}
async fn verify_directory(
    path: &Path,
    files: impl Iterator<Item = &ModelFile>,
    proven: &Proven,
) -> Result<(), Error> {
    for file in files {
        let mut cursor = path.to_path_buf();
        for part in file.path.split('/') {
            cursor.push(part);
            let found = std::fs::symlink_metadata(&cursor).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => {
                    Error::Invalid(format!("missing file: {}", path.join(&file.path).display()))
                }
                _ => e.into(),
            })?;
            if found.file_type().is_symlink() {
                return Err(Error::Invalid(
                    "model directory contains a symbolic link".into(),
                ));
            }
        }
        verify_file(&cursor, file, proven).await?;
    }
    Ok(())
}
impl Client {
    /// Check the files of an installation. People can move or edit them, so say how to repair it.
    pub(crate) async fn check_installed(
        &self,
        entry: &Installed,
        installed: &[Installed],
    ) -> Result<(), Error> {
        let checked = verify_directory(&entry.path, entry.present(), &self.proven).await;
        checked.map_err(|e| Error::Invalid(repair(entry, installed, &e)))
    }
    /// Those of these files that the store has, but with other bytes now. It links to the
    /// installed and published files, which people can change in place. `since` skips those
    /// with an earlier date: a publication can take minutes to read.
    pub(crate) async fn edited(
        &self,
        files: impl IntoIterator<Item = &ModelFile>,
        since: Option<SystemTime>,
    ) -> Vec<ModelFile> {
        let links = self.paths.node().join("exports");
        let mut edited = Vec::new();
        for file in files.into_iter().filter(|f| Node::links(f.size)) {
            let link = links.join(file.hash.to_string());
            let date = std::fs::metadata(&link).and_then(|link| link.modified());
            if since.is_some_and(|since| date.is_ok_and(|date| date < since)) {
                continue;
            }
            // A link that is missing or out of reach says nothing about the bytes.
            if let Err(Error::Invalid(_)) = verify_file(&link, file, &self.proven).await {
                edited.push(file.clone());
            }
        }
        edited
    }
}
async fn verify_file(path: &Path, expected: &ModelFile, proven: &Proven) -> Result<(), Error> {
    let file = tokio::fs::File::open(path).await?.into_std().await;
    if file.metadata()?.len() != expected.size {
        return Err(Error::Invalid(format!(
            "wrong file size: {}",
            path.display()
        )));
    }
    // Taken before the bytes are read, which can take minutes: a change made meanwhile shows
    // next time.
    let state = file_state(&file).map(|state| (expected.hash, state));
    if let Some(state) = &state
        && proven.lock().is_ok_and(|proven| proven.contains(state))
    {
        return Ok(());
    }
    if hash_file(file).await? != expected.hash {
        return Err(Error::Invalid(format!(
            "file verification failed: {}",
            path.display()
        )));
    }
    if let Some(state) = state
        && let Ok(mut proven) = proven.lock()
    {
        proven.insert(state);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paths;
    use std::time::Duration;

    fn expected(bytes: &[u8]) -> ModelFile {
        ModelFile {
            path: "weights.bin".into(),
            size: bytes.len() as u64,
            hash: ContentId::of(bytes),
        }
    }

    #[tokio::test]
    async fn a_file_is_read_again_after_a_change() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("weights.bin");
        let now = || file_state(&std::fs::File::open(&path).unwrap()).unwrap();
        let (original, modified) = (expected(b"original"), expected(b"modified"));
        let proven = Proven::default();
        std::fs::write(&path, b"original").unwrap();
        verify_file(&path, &original, &proven).await.unwrap();
        assert!(proven.lock().unwrap().contains(&(original.hash, now())));
        // The proof is for these bytes only. Another version can expect others here.
        let other = verify_file(&path, &modified, &proven).await;
        assert!(matches!(other, Err(Error::Invalid(_))));

        // The clock of a filesystem moves in steps of some milliseconds.
        let before = now();
        let date = std::fs::metadata(&path).unwrap().modified().unwrap();
        for _ in 0..1_000 {
            std::fs::write(&path, b"modified").unwrap();
            // As `cp -p` and rsync do. On Windows this hides the edit.
            if cfg!(unix) {
                let file = std::fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(date).unwrap();
            }
            if now() != before {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let edited = verify_file(&path, &original, &proven).await;
        assert!(matches!(edited, Err(Error::Invalid(_))));
    }

    /// Windows dates files in steps of 16 ms, so two files can well have the same dates.
    #[tokio::test]
    async fn a_file_does_not_vouch_for_another_with_the_same_dates() {
        let folder = tempfile::tempdir().unwrap();
        let [right, wrong] = ["right", "wrong"].map(|name| folder.path().join(name));
        std::fs::write(&right, b"original").unwrap();
        std::fs::write(&wrong, b"modified").unwrap();
        let dates = std::fs::FileTimes::new().set_modified(SystemTime::UNIX_EPOCH);
        #[cfg(windows)]
        let dates = std::os::windows::fs::FileTimesExt::set_created(dates, SystemTime::UNIX_EPOCH);
        for path in [&right, &wrong] {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_times(dates).unwrap();
        }
        let (original, proven) = (expected(b"original"), Proven::default());
        verify_file(&right, &original, &proven).await.unwrap();
        let other = verify_file(&wrong, &original, &proven).await;
        assert!(matches!(other, Err(Error::Invalid(_))));
    }

    /// The bytes that are already read do not show it, so the date must be the one from before.
    #[tokio::test]
    async fn an_edit_during_the_reading_is_noticed_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("weights.bin");
        let bytes = vec![7; 8 << 20];
        let original = expected(&bytes);
        // One step can read several megabytes, so the reading may end before the edit.
        for _ in 0..100 {
            let proven = Proven::default();
            std::fs::write(&path, &bytes).unwrap();
            // So that the edit has another date. Windows dates files in steps of 16 ms.
            tokio::time::sleep(Duration::from_millis(30)).await;
            let mut reading = std::pin::pin!(verify_file(&path, &original, &proven));
            let mut steps = 0;
            let read = std::future::poll_fn(|cx| {
                steps += 1;
                // By then the file is open and its first megabyte is read.
                if steps == 4 {
                    let mut file = std::fs::File::options().write(true).open(&path).unwrap();
                    std::io::Write::write_all(&mut file, b"edited").unwrap();
                }
                reading.as_mut().poll(cx)
            });
            read.await.unwrap();
            if steps > 4 {
                let edited = verify_file(&path, &original, &proven).await;
                assert!(matches!(edited, Err(Error::Invalid(_))));
                return;
            }
        }
        panic!("the reading always ends before the edit");
    }

    #[tokio::test]
    async fn an_open_client_reads_its_library_once() {
        let home = tempfile::tempdir().unwrap();
        let client = Client::open(Paths::at(home.path()), true).unwrap();
        let (path, links) = (
            home.path().join("model"),
            client.paths.node().join("exports"),
        );
        let file = expected(&[1; 32 * 1024]);
        let (installed, link) = (path.join(&file.path), links.join(file.hash.to_string()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::create_dir_all(&links).unwrap();
        std::fs::write(&installed, [2; 32 * 1024]).unwrap();
        std::fs::hard_link(&installed, &link).unwrap();
        let manifest = Manifest {
            v: 1,
            name: "Demo/Model".parse().unwrap(),
            version: "1".into(),
            license: "MIT".into(),
            description: String::new(),
            files: vec![file.clone()],
            upstream: None,
        };
        let entry = Installed {
            id: ContentId::of(&manifest.bytes().unwrap()),
            manifest,
            path,
            managed: true,
            shared: Some(true),
            files: None,
        };
        assert!(client.check_installed(&entry, &[]).await.is_err());
        assert_eq!(
            client.edited(entry.present(), None).await,
            entry.manifest.files
        );
        // Nothing reads a proven file, so nothing sees that this proof is wrong. It holds for
        // the link too, which is the same file.
        let state = file_state(&std::fs::File::open(&installed).unwrap()).unwrap();
        client.proven.lock().unwrap().insert((file.hash, state));
        client.check_installed(&entry, &[]).await.unwrap();
        assert_eq!(client.edited(entry.present(), None).await, []);
    }
}
