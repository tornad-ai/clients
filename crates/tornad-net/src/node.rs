use crate::{Error, file, identity, network};
use futures_lite::StreamExt;
use iroh::{
    Endpoint, EndpointAddr, EndpointId,
    address_lookup::memory::MemoryLookup,
    endpoint::{QuicTransportConfig, presets},
    protocol::Router,
};
use iroh_blobs::{
    BlobsProtocol, Hash,
    api::{
        blobs::{AddPathOptions, BlobStatus, ExportMode, ExportOptions, ImportMode},
        downloader::{DownloadProgressItem, Downloader},
    },
    store::{
        GcConfig, ProtectOutcome,
        fs::{
            FsStore,
            options::{InlineOptions, Options, PathOptions},
        },
    },
    util::connection_pool,
};
use std::{
    collections::{HashMap, HashSet},
    num::NonZeroU64,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::io::AsyncReadExt;
use tornad_core::{ContentId, ModelFile};

/// Time without new verified bytes that a fetch tolerates.
#[derive(Clone, Copy)]
struct Patience {
    /// Abandons one attempt; QUIC itself timed out a dead peer after 30 s.
    stall: Duration,
    /// Across attempts, before fetch gives up.
    total: Duration,
}
const PATIENCE: Patience = Patience {
    stall: Duration::from_secs(30),
    total: Duration::from_secs(120),
};

/// What a provider may send of one file before this node acknowledges it. The 1.25 MB default
/// capped a file 100 ms away at 9 MB/s on a clean link, this one at 13. It stays under 2,048
/// packets: past that, noq 1.7 closes a connection whose stream has too many gaps, as a loss
/// burst can leave (n0-computer/noq#891).
const FILE_WINDOW: u32 = 2 * 1024 * 1024;

fn browser_enabled(local_only: bool, setting: Option<&std::ffi::OsStr>) -> bool {
    !local_only && setting.is_none_or(|value| value == "1")
}

fn stun_url(setting: Option<String>) -> Option<String> {
    match setting {
        None => Some("stun:stun.cloudflare.com:3478".into()),
        Some(url) if url.starts_with("stun:") => Some(url),
        _ => None,
    }
}

/// How long a provider that brought nothing stays behind the others. It may only have been
/// restarting, and the next one can be far slower, so a long download goes back to it.
const BEHIND: Duration = Duration::from_secs(5 * 60);

/// The given order, with the providers that lately brought nothing last, oldest failure first.
fn by_reliability(
    providers: &[EndpointId],
    failed: &HashMap<EndpointId, Instant>,
    now: Instant,
) -> Vec<EndpointId> {
    let lately = |at: &&Instant| now.duration_since(**at) < BEHIND;
    let mut ordered = providers.to_vec();
    ordered.sort_by_key(|id| failed.get(id).filter(lately));
    ordered
}

/// Highest verified byte count of a fetch, and when it last grew.
struct Seen {
    bytes: u64,
    at: Instant,
}

/// Transport events, with no presentation assumptions.
#[derive(Clone, Debug)]
pub enum Transfer {
    /// Absolute number of verified bytes available in the current blob.
    Progress(u64),
    /// Blob was already complete locally.
    Cached,
}
/// A persistent blob store and endpoint. Call shutdown to flush and close it.
pub struct Node {
    router: Router,
    pub(crate) store: FsStore,
    addresses: MemoryLookup,
    exports: PathBuf,
    unclaimed: PathBuf,
    pub(crate) sharing: Option<crate::sharing::Sharing>,
    /// Providers that brought nothing when asked for a file, and when. The next files avoid them.
    failed: Mutex<HashMap<EndpointId, Instant>>,
}
impl Node {
    /// Open a stable identity and store. Local-only mode disables relays and public discovery.
    pub async fn open(root: &Path, local_only: bool) -> Result<Self, Error> {
        Self::open_with_policy(root, local_only, None, false, None, None).await
    }

    /// Open with incoming transfers denied until the validated shared set is ready.
    pub async fn restricted(root: &Path, local_only: bool) -> Result<Self, Error> {
        let closed = Some(Default::default());
        Self::open_with_policy(root, local_only, closed, false, None, None).await
    }

    /// Open a restricted seeder. Public seeders accept browsers unless explicitly disabled.
    pub async fn seeder(root: &Path, local_only: bool) -> Result<Self, Error> {
        Self::seeder_with(root, local_only, None, None).await
    }

    /// Like [Self::seeder], with optional bounded local WebRTC diagnostics, and an optional
    /// limit in bytes per second for all peers together, browsers included.
    pub async fn seeder_with(
        root: &Path,
        local_only: bool,
        stats: Option<tokio::sync::mpsc::Sender<crate::BrowserStats>>,
        upload_limit: Option<NonZeroU64>,
    ) -> Result<Self, Error> {
        let browser = browser_enabled(local_only, std::env::var_os("TORNAD_WEBRTC").as_deref());
        let closed = Some(Default::default());
        Self::open_with_policy(root, local_only, closed, browser, stats, upload_limit).await
    }

    /// Like [Self::restricted], with the upload limit of [Self::seeder_with].
    pub async fn restricted_with(
        root: &Path,
        local_only: bool,
        upload_limit: Option<NonZeroU64>,
    ) -> Result<Self, Error> {
        let closed = Some(Default::default());
        Self::open_with_policy(root, local_only, closed, false, None, upload_limit).await
    }

    /// Authorize exactly these verified hashes for the lifetime of this node.
    pub fn share(&self, hashes: HashSet<ContentId>) -> Result<(), Error> {
        self.sharing
            .as_ref()
            .ok_or_else(|| Error::Invalid("unrestricted node".into()))?
            .activate(hashes)
    }

    async fn open_with_policy(
        root: &Path,
        local_only: bool,
        sharing: Option<crate::sharing::Sharing>,
        browser: bool,
        stats: Option<tokio::sync::mpsc::Sender<crate::BrowserStats>>,
        upload_limit: Option<NonZeroU64>,
    ) -> Result<Self, Error> {
        std::fs::create_dir_all(root)?;
        let key = identity::load_or_create(&root.join("node.key"))?;
        let addresses = MemoryLookup::new();
        let builder = if local_only {
            Endpoint::builder(presets::Minimal)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .map_err(network)?
        } else {
            Endpoint::builder(presets::N0)
                .address_lookup(iroh_mainline_address_lookup::DhtAddressLookup::builder())
        };
        let transport = QuicTransportConfig::builder()
            .stream_receive_window(FILE_WINDOW.into())
            .build();
        let endpoint = builder
            .secret_key(key)
            .transport_config(transport)
            .address_lookup(addresses.clone())
            .bind()
            .await
            .map_err(network)?;
        let store = match FsStore::load(root.join("blobs")).await {
            Ok(s) => s,
            Err(e) => {
                endpoint.close().await;
                return Err(network(e));
            }
        };
        let events = sharing.as_ref().map(|s| s.intercept(upload_limit));
        let protocol = BlobsProtocol::new(&store, events);
        let mut router = Router::builder(endpoint.clone());
        if browser && sharing.is_some() {
            let stun = stun_url(std::env::var("TORNAD_STUN_URL").ok());
            let browser = crate::browser::Browser::new(
                endpoint.secret_key().clone(),
                protocol.clone(),
                stun,
                stats,
            );
            router = router.accept(tornad_rtc::SIGNAL_ALPN, browser);
        }
        let router = router.accept(iroh_blobs::ALPN, protocol).spawn();
        Ok(Self {
            sharing,
            router,
            store,
            addresses,
            exports: std::path::absolute(root.join("exports"))?,
            unclaimed: std::path::absolute(root.join("unclaimed"))?,
            failed: Mutex::default(),
        })
    }
    /// Ed25519 signature by this node's key; its public key is the endpoint id.
    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.router.endpoint().secret_key().sign(message).to_bytes()
    }
    /// Public endpoint key, in hexadecimal.
    pub fn id(&self) -> String {
        self.router.endpoint().id().to_string()
    }
    /// Portable endpoint address for direct/local connections without public discovery.
    pub fn address(&self) -> Result<String, Error> {
        serde_json::to_string(&self.router.endpoint().addr()).map_err(network)
    }
    /// Wait briefly for relay/address publication before displaying a seed address.
    pub async fn online(&self) {
        let _ =
            tokio::time::timeout(Duration::from_secs(10), self.router.endpoint().online()).await;
    }
    /// Add verified bytes and retain them across restarts.
    pub async fn import_bytes(&self, bytes: &[u8]) -> Result<ContentId, Error> {
        let tag = self.store.blobs().add_slice(bytes).await.map_err(network)?;
        let id = ContentId::from_bytes(*tag.hash.as_bytes());
        self.store
            .tags()
            .set(id.to_string(), tag.hash)
            .await
            .map_err(network)?;
        Ok(id)
    }
    /// Copy a file into the store, checking its expected identity.
    pub async fn import_file(&self, path: &Path, expected: ContentId) -> Result<(), Error> {
        let tag = self
            .store
            .blobs()
            .add_path(std::path::absolute(path)?)
            .await
            .map_err(storage)?;
        if tag.hash.as_bytes() != &expected.bytes() {
            return Err(Error::Invalid(format!(
                "file hash mismatch: {}",
                path.display()
            )));
        }
        self.store
            .tags()
            .set(expected.to_string(), tag.hash)
            .await
            .map_err(network)?;
        Ok(())
    }
    /// Retain an immutable local file through a stable hard link, verifying its hash.
    /// Unlike import_file, subsequent in-place changes affect the cache. Callers must
    /// treat the source as immutable; removing or renaming it is safe.
    pub async fn retain_file(&self, path: &Path, expected: ContentId) -> Result<(), Error> {
        self.link_file(path, expected).await?;
        // Someone shares this file now, so it is no longer what a download left.
        claim(&self.unclaimed, expected)
    }
    async fn link_file(&self, path: &Path, expected: ContentId) -> Result<(), Error> {
        let anchor = self.exports.join(expected.to_string());
        std::fs::create_dir_all(&self.exports)?;
        // An older link can lead to another file, which someone changed since. The store must
        // not see it: it would remember this path for the bytes that are there now.
        if let Ok(linked) = std::fs::File::open(&anchor)
            && !file::same(&linked, &std::fs::File::open(path)?)
            && file::hash_file(linked).await? != expected
        {
            std::fs::remove_file(&anchor).map_err(|e| kept(&anchor, &e))?;
        }
        let created = match std::fs::hard_link(path, &anchor) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                // Cross-volume retention necessarily owns a separate payload on this volume.
                file::check_space(&self.exports, std::fs::metadata(path)?.len())?;
                self.import_file(path, expected).await?;
                return self.export_anchor(expected, &anchor).await;
            }
            Err(e) => return Err(e.into()),
        };
        let result = async {
            let tag = self
                .store
                .blobs()
                .add_path_with_opts(AddPathOptions {
                    path: anchor.clone(),
                    mode: ImportMode::TryReference,
                    format: iroh_blobs::BlobFormat::Raw,
                })
                .await
                .map_err(storage)?;
            if tag.hash.as_bytes() != &expected.bytes() {
                return Err(Error::Invalid(format!(
                    "{} changed while it was read",
                    path.display()
                )));
            }
            self.store
                .tags()
                .set(expected.to_string(), tag.hash)
                .await
                .map_err(network)?;
            Ok(())
        }
        .await;
        if result.is_err() && created {
            let _ = std::fs::remove_file(anchor);
        }
        result
    }
    /// Fetch a verified raw blob with persistent partial-download protection and provider fallback.
    pub async fn fetch(
        &self,
        id: ContentId,
        from: &[String],
        limit: u64,
        emit: impl FnMut(Transfer),
    ) -> Result<(), Error> {
        self.fetch_within(id, from, limit, emit, PATIENCE).await
    }
    fn failures(&self) -> MutexGuard<'_, HashMap<EndpointId, Instant>> {
        self.failed.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Try this provider after the others for a while. It is never excluded.
    fn demote(&self, provider: EndpointId) {
        self.failures().insert(provider, Instant::now());
    }
    async fn fetch_within(
        &self,
        id: ContentId,
        from: &[String],
        limit: u64,
        mut emit: impl FnMut(Transfer),
        patience: Patience,
    ) -> Result<(), Error> {
        let hash = Hash::from_bytes(id.bytes());
        if let BlobStatus::Complete { size } =
            self.store.blobs().status(hash).await.map_err(network)?
        {
            if size > limit {
                return Err(Error::Invalid(
                    "cached blob exceeds declared size limit".into(),
                ));
            }
            emit(Transfer::Cached);
            return Ok(());
        }
        let mut providers = Vec::new();
        for value in from {
            let peer: EndpointId = if value.starts_with('{') {
                let addr: EndpointAddr = serde_json::from_str(value).map_err(network)?;
                let peer = addr.id;
                self.addresses.add_endpoint_info(addr);
                peer
            } else {
                value.parse().map_err(network)?
            };
            if peer != self.router.endpoint().id() {
                providers.push(peer);
            }
        }
        if providers.is_empty() {
            return Err(Error::Invalid("no remote provider; use --from <endpoint-id> (or a different --home for a second local node)".into()));
        }
        // Persistent before download: interrupted blobs remain available for resume.
        self.store
            .tags()
            .set(id.to_string(), hash)
            .await
            .map_err(network)?;
        // A network change can leave the connection stalled or dead; a fresh attempt resumes
        // from the verified bytes already stored, with another provider first if there is one.
        // Give up once nothing new arrives for a while.
        let mut seen = Seen {
            bytes: 0,
            at: Instant::now(),
        };
        let mut pause = Duration::from_secs(1);
        loop {
            let before = seen.bytes;
            let ordered = by_reliability(&providers, &self.failures(), Instant::now());
            let Err(e) = self
                .attempt(hash, ordered, limit, &mut seen, &mut emit, patience.stall)
                .await?
            else {
                return Ok(());
            };
            if seen.bytes > before {
                pause = Duration::from_secs(1);
            }
            if seen.at.elapsed() >= patience.total {
                return Err(e);
            }
            tracing::warn!(%id, error = %e, "download interrupted; retrying");
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(Duration::from_secs(8));
        }
    }
    /// One download pass with a fresh connection pool, so a stalled connection is not reused.
    /// The outer error is final; the inner one is worth another attempt.
    async fn attempt(
        &self,
        hash: Hash,
        providers: Vec<EndpointId>,
        limit: u64,
        seen: &mut Seen,
        emit: &mut impl FnMut(Transfer),
        stall: Duration,
    ) -> Result<Result<(), Error>, Error> {
        // The pool's 1 s default dropped every relayed provider: with UDP blocked, lookup
        // plus handshake over the relay took 1 to 2 s.
        let downloader = Downloader::new_with_opts(
            &self.store,
            self.router.endpoint(),
            connection_pool::Options {
                connect_timeout: Duration::from_secs(20),
                ..Default::default()
            },
        );
        let mut stream = downloader
            .download(hash, providers)
            .stream()
            .await
            .map_err(network)?;
        // The provider in use, until it brings new bytes. A cut says nothing about one that did:
        // its owner restarted it, or this network changed.
        let mut silent = None;
        loop {
            let Ok(item) = tokio::time::timeout(stall, stream.next()).await else {
                // The downloader only moves on when a provider fails, and this one is still
                // connected.
                if let Some(id) = silent {
                    self.demote(id);
                }
                return Ok(Err(Error::Invalid(
                    "download stalled for 30 seconds; retry to resume".into(),
                )));
            };
            match item {
                Some(DownloadProgressItem::Progress(bytes)) => {
                    if bytes > limit {
                        return Err(Error::Invalid(
                            "download exceeds its declared size limit".into(),
                        ));
                    }
                    if bytes > seen.bytes {
                        *seen = Seen {
                            bytes,
                            at: Instant::now(),
                        };
                        silent = None;
                    }
                    emit(Transfer::Progress(bytes));
                }
                Some(DownloadProgressItem::TryProvider { id, .. }) => silent = Some(id),
                Some(DownloadProgressItem::ProviderFailed { id, .. }) if silent == Some(id) => {
                    self.demote(id);
                }
                Some(DownloadProgressItem::Error(e)) => return Ok(Err(network(e))),
                Some(DownloadProgressItem::DownloadError) => {
                    return Ok(Err(Error::Invalid(
                        "all providers failed; retry to resume".into(),
                    )));
                }
                None => break,
                _ => {}
            }
        }
        if !self.store.blobs().has(hash).await.map_err(network)? {
            return Ok(Err(Error::Invalid(
                "transfer ended before the blob was complete; retry to resume".into(),
            )));
        }
        Ok(Ok(()))
    }
    /// Read bounded metadata; never load large model weights into memory.
    pub async fn read(&self, id: ContentId, limit: u64) -> Result<Vec<u8>, Error> {
        let reader = self.store.blobs().reader(Hash::from_bytes(id.bytes()));
        let mut bytes = Vec::new();
        reader
            .take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() as u64 > limit {
            return Err(Error::Invalid("metadata exceeds its size limit".into()));
        }
        Ok(bytes)
    }
    /// Export verified bytes without duplicating their storage on the same filesystem.
    ///
    /// Iroh references a stable cache anchor; the caller receives a hard link which can
    /// be renamed or removed without invalidating the store. Never modify a linked file in
    /// place. Small files are copies, because people do edit a configuration. Another volume
    /// gets copies too, unknown to the store: it would read them even once the drive is gone.
    pub async fn export(&self, id: ContentId, path: &Path) -> Result<(), Error> {
        let path = std::path::absolute(path)?;
        let parent = path
            .parent()
            .ok_or_else(|| Error::Invalid("export needs a parent".into()))?;
        std::fs::create_dir_all(parent)?;
        let hash = Hash::from_bytes(id.bytes());
        let status = self.store.blobs().status(hash).await.map_err(network)?;
        if let BlobStatus::Complete { size } = status
            && !Self::links(size)
        {
            let copy = self.store.blobs().export(hash, path);
            return copy.await.map(drop).map_err(network);
        }
        let anchor = self.exports.join(id.to_string());
        if !anchor.try_exists()? {
            std::fs::create_dir_all(&self.unclaimed)?;
            std::fs::write(self.unclaimed.join(id.to_string()), [])?;
        }
        self.export_anchor(id, &anchor).await?;
        match std::fs::hard_link(&anchor, &path) {
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                file::copy(&anchor, &path).await?;
            }
            linked => linked?,
        }
        Ok(())
    }
    /// Keep these exports: an installation has them now. Until then, an anchor is only what an
    /// unfinished download left, and nothing else tells it from a file that is shared.
    pub fn claim(root: &Path, ids: impl IntoIterator<Item = ContentId>) -> Result<(), Error> {
        let unclaimed = root.join("unclaimed");
        ids.into_iter().try_for_each(|id| claim(&unclaimed, id))
    }
    /// Whether the store at `root` keeps this file for someone who shares or installed it.
    pub fn keeps(root: &Path, id: ContentId) -> bool {
        let id = id.to_string();
        root.join("exports").join(&id).exists() && !root.join("unclaimed").join(&id).exists()
    }
    /// Whether the store only links to a file of this size. It has its own copy of smaller ones.
    pub fn links(size: u64) -> bool {
        size > InlineOptions::default().max_data_inlined
    }
    async fn export_anchor(&self, id: ContentId, target: &Path) -> Result<(), Error> {
        if target.try_exists()? {
            if !std::fs::symlink_metadata(target)?.is_file() {
                return Err(Error::Invalid(
                    "export cache anchor is not a regular file".into(),
                ));
            }
            return Ok(());
        }
        self.store
            .blobs()
            .export_with_opts(ExportOptions {
                hash: Hash::from_bytes(id.bytes()),
                mode: ExportMode::TryReference,
                target: target.to_path_buf(),
            })
            .await
            .map_err(network)?;
        Ok(())
    }
    /// Whether the blob is complete in the local store.
    pub async fn has(&self, id: ContentId) -> Result<bool, Error> {
        let hash = Hash::from_bytes(id.bytes());
        let status = self.store.blobs().status(hash).await.map_err(network)?;
        Ok(matches!(status, BlobStatus::Complete { .. }))
    }
    /// Delete these blobs, complete or partial, from the store at `root` with their tags and
    /// export anchors, so their bytes leave the disk. Other blobs are untouched. Open no node
    /// on `root` meanwhile.
    pub async fn purge(root: &Path, ids: &[ContentId]) -> Result<(), Error> {
        Self::collect(root, ids).await?;
        match unlink(root, ids).pop() {
            Some((link, e)) => Err(kept(&link, &e)),
            None => Self::claim(root, ids.iter().copied()),
        }
    }
    /// Stop using links to files that someone changed. The blobs are then missing, except
    /// those of which the store has a copy of its own. Open no node on `root` meanwhile.
    ///
    /// Returns the links that could not be deleted. Only [`Self::retain_file`] replaces them.
    pub async fn forget_links(
        root: &Path,
        files: &[ModelFile],
    ) -> Result<Vec<(PathBuf, std::io::Error)>, Error> {
        let store = PathOptions::new(&root.join("blobs"));
        // A stopped download can leave the start of the file there.
        let own = |file: &ModelFile| {
            let data = store.data_path(&Hash::from_bytes(file.hash.bytes()));
            std::fs::metadata(data).is_ok_and(|data| data.len() == file.size)
        };
        let linked: Vec<_> = files.iter().filter(|f| !own(f)).map(|f| f.hash).collect();
        Self::collect(root, &linked).await?;
        let links: Vec<_> = files.iter().map(|f| f.hash).collect();
        Ok(unlink(root, &links))
    }
    /// iroh-blobs deletes only through garbage collection, so one collection runs with every
    /// other blob protected.
    async fn collect(root: &Path, ids: &[ContentId]) -> Result<(), Error> {
        let hashes = ids.iter().map(|id| Hash::from_bytes(id.bytes()));
        // The store always has the empty blob, so waiting for its end would never end.
        let doomed: HashSet<Hash> = hashes.filter(|hash| *hash != Hash::EMPTY).collect();
        if doomed.is_empty() {
            return Ok(());
        }
        let keep: Arc<OnceLock<HashSet<Hash>>> = Arc::default();
        let done = Arc::new(AtomicBool::new(false));
        let (protect, finished) = (keep.clone(), done.clone());
        let blobs = root.join("blobs");
        let mut options = Options::new(&blobs);
        options.gc = Some(GcConfig {
            interval: Duration::from_millis(100),
            add_protected: Some(Arc::new(move |live: &mut HashSet<Hash>| {
                // Until the other blobs are listed, nothing may be collected. Once the purge
                // is done, later runs would only race the store shutting down.
                let outcome = match protect.get() {
                    Some(_) if finished.load(Ordering::Relaxed) => ProtectOutcome::Abort,
                    Some(keep) => {
                        live.extend(keep.iter().copied());
                        ProtectOutcome::Continue
                    }
                    None => ProtectOutcome::Abort,
                };
                Box::pin(std::future::ready(outcome))
            })),
        });
        let store = FsStore::load_with_opts(blobs.join("blobs.db"), options)
            .await
            .map_err(network)?;
        let result = async {
            // Imports also leave `auto-…` tags, so match tags by hash, not by name.
            let mut doomed_tags = Vec::new();
            let mut tags = store.tags().list().await.map_err(network)?;
            while let Some(tag) = tags.next().await {
                let tag = tag.map_err(network)?;
                if doomed.contains(&tag.hash) {
                    doomed_tags.push(tag.name);
                }
            }
            for name in doomed_tags {
                store.tags().delete(name).await.map_err(network)?;
            }
            let others = store
                .blobs()
                .list()
                .hashes()
                .await
                .map_err(network)?
                .into_iter()
                .filter(|hash| !doomed.contains(hash))
                .collect();
            let _ = keep.set(others);
            let deadline = Instant::now() + Duration::from_secs(60);
            for hash in &doomed {
                while !matches!(
                    store.blobs().status(*hash).await.map_err(network)?,
                    BlobStatus::NotFound
                ) {
                    if Instant::now() > deadline {
                        return Err(Error::Invalid(
                            "the blob store did not release the files in time".into(),
                        ));
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
            done.store(true, Ordering::Relaxed);
            store.sync_db().await.map_err(network)
        }
        .await;
        let shutdown = store.shutdown().await.map_err(network);
        result?;
        shutdown
    }
    /// Stop accepting connections and flush the persistent store.
    pub async fn shutdown(self) -> Result<(), Error> {
        // BlobsProtocol shuts down and flushes its store when the router stops.
        self.router.shutdown().await.map_err(network)
    }
}

fn claim(unclaimed: &Path, id: ContentId) -> Result<(), Error> {
    match std::fs::remove_file(unclaimed.join(id.to_string())) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
/// Referenced exports point at these anchors; the store never deletes external files. Returns
/// those that stay, for example because another program uses the file on Windows.
fn unlink(root: &Path, ids: &[ContentId]) -> Vec<(PathBuf, std::io::Error)> {
    let links = ids
        .iter()
        .map(|id| root.join("exports").join(id.to_string()));
    links
        .filter_map(|link| match std::fs::remove_file(&link) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Some((link, e)),
            _ => None,
        })
        .collect()
}
/// The first cause, such as a full disk. The store's own message is only "Error::Io".
fn storage(e: impl std::error::Error) -> Error {
    let mut cause: &dyn std::error::Error = &e;
    while let Some(source) = cause.source() {
        cause = source;
    }
    Error::Invalid(cause.to_string())
}
fn kept(link: &Path, e: &std::io::Error) -> Error {
    Error::Invalid(format!("cannot delete {}: {e}", link.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_seeding_defaults_to_public_seeders_only() {
        assert!(browser_enabled(false, None));
        assert!(browser_enabled(false, Some("1".as_ref())));
        for value in ["0", "", "invalid"] {
            assert!(!browser_enabled(false, Some(value.as_ref())));
        }
        assert!(!browser_enabled(true, None));
        assert!(!browser_enabled(true, Some("1".as_ref())));
    }

    #[test]
    fn browser_stun_respects_explicit_configuration() {
        assert_eq!(
            stun_url(None).as_deref(),
            Some("stun:stun.cloudflare.com:3478")
        );
        let custom = "stun:relay.example:3478".to_string();
        assert_eq!(stun_url(Some(custom.clone())), Some(custom));
        assert_eq!(stun_url(Some(String::new())), None);
        assert_eq!(stun_url(Some("turn:relay.example".into())), None);
    }

    #[tokio::test]
    async fn an_edit_in_place_reaches_the_store_only_through_a_link() {
        let home = tempfile::tempdir().unwrap();
        let node = Node::open(&home.path().join("node"), true).await.unwrap();
        let small = InlineOptions::default().max_data_inlined;
        for (size, linked) in [(small, false), (small + 1, true)] {
            let [original, changed] = [1, 2].map(|byte| vec![byte; size as usize]);
            let id = node.import_bytes(&original).await.unwrap();
            let path = home.path().join(size.to_string());
            node.export(id, &path).await.unwrap();
            std::fs::write(&path, &changed).unwrap();
            let read = node.read(id, size).await.unwrap();
            assert!(read == if linked { changed } else { original });
            assert_eq!(Node::links(size), linked);
        }
        node.shutdown().await.unwrap();
    }

    /// An edit in place reaches the link, and an interrupted repair can leave it behind.
    #[tokio::test]
    async fn a_link_to_a_changed_file_is_replaced() {
        let home = tempfile::tempdir().unwrap();
        let node = Node::open(&home.path().join("node"), true).await.unwrap();
        let [first, second] = ["first", "second"].map(|name| home.path().join(name));
        let [original, changed] = [1, 2].map(|byte| vec![byte; 64 * 1024]);
        let id = ContentId::of(&original);
        for path in [&first, &second] {
            std::fs::write(path, &original).unwrap();
        }
        node.retain_file(&first, id).await.unwrap();
        std::fs::write(&first, &changed).unwrap();
        assert!(node.retain_file(&first, id).await.is_err());
        node.retain_file(&second, id).await.unwrap();
        assert!(node.read(id, 1 << 20).await.unwrap() == original);
        // A good link stays, although this copy is another file.
        std::fs::write(&first, &original).unwrap();
        node.retain_file(&first, id).await.unwrap();
        std::fs::write(&first, &changed).unwrap();
        assert!(node.read(id, 1 << 20).await.unwrap() == original);
        node.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn only_a_file_that_is_shared_or_installed_is_kept() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("node");
        let node = Node::open(&root, true).await.unwrap();
        let bytes = vec![1; 64 * 1024];
        let id = node.import_bytes(&bytes).await.unwrap();
        let [exported, wrong] = ["exported", "wrong"].map(|name| home.path().join(name));
        node.export(id, &exported).await.unwrap();
        assert!(!Node::keeps(&root, id));
        // Sharing that fails does not count.
        assert!(node.retain_file(&wrong, id).await.is_err());
        assert!(!Node::keeps(&root, id));
        node.retain_file(&exported, id).await.unwrap();
        assert!(Node::keeps(&root, id));
        node.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn forgetting_a_link_keeps_the_own_copy_of_the_store() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("node");
        let link = |id: ContentId| root.join("exports").join(id.to_string());
        let store = PathOptions::new(&root.join("blobs"));
        let [own, linked, partial] = [1, 2, 3].map(|byte| vec![byte; 64 * 1024]);
        let node = Node::open(&root, true).await.unwrap();
        let own = node.import_bytes(&own).await.unwrap();
        let [linked, partial] = [linked, partial].map(|bytes| {
            let id = ContentId::of(&bytes);
            let path = home.path().join(id.to_string());
            std::fs::write(&path, &bytes).unwrap();
            (path, id)
        });
        for (path, id) in [&linked, &partial] {
            node.retain_file(path, *id).await.unwrap();
        }
        node.shutdown().await.unwrap();

        // The store does not delete this when the file then arrives through a link.
        let left = store.data_path(&Hash::from_bytes(partial.1.bytes()));
        std::fs::write(left, [3; 1024]).unwrap();
        std::fs::write(link(own), b"changed").unwrap();
        let files = [own, linked.1, partial.1].map(|hash| ModelFile {
            path: "weights.bin".into(),
            size: 64 * 1024,
            hash,
        });
        assert!(Node::forget_links(&root, &files).await.unwrap().is_empty());
        assert!(!files.iter().any(|file| link(file.hash).exists()));
        let node = Node::open(&root, true).await.unwrap();
        assert!(node.has(own).await.unwrap());
        assert!(!node.has(linked.1).await.unwrap());
        assert!(!node.has(partial.1).await.unwrap());
        node.shutdown().await.unwrap();

        // Nothing can delete the empty blob, which a model can have.
        let ids = [own, ContentId::of(b"")];
        let purge = tokio::time::timeout(Duration::from_secs(30), Node::purge(&root, &ids));
        purge.await.unwrap().unwrap();
        let node = Node::open(&root, true).await.unwrap();
        assert!(!node.has(own).await.unwrap());
        node.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn referenced_export_survives_rename_restart_and_removal_without_payload_copy() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("node");
        let stage = home.path().join("staging");
        let final_dir = home.path().join("installed");
        let bytes = vec![17; 4 * 1024 * 1024];
        let node = Node::open(&root, true).await.unwrap();
        let id = node.import_bytes(&bytes).await.unwrap();
        node.export(id, &stage.join("model.bin")).await.unwrap();
        std::fs::rename(&stage, &final_dir).unwrap();
        node.shutdown().await.unwrap();
        let anchor = root.join("exports").join(id.to_string());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let cache = std::fs::metadata(&anchor).unwrap();
            let export = std::fs::metadata(final_dir.join("model.bin")).unwrap();
            assert_eq!((cache.dev(), cache.ino()), (export.dev(), export.ino()));
        }
        fn large_files(root: &Path) -> usize {
            std::fs::read_dir(root)
                .unwrap()
                .map(|e| {
                    let e = e.unwrap();
                    let meta = e.metadata().unwrap();
                    if meta.is_dir() {
                        large_files(&e.path())
                    } else {
                        usize::from(meta.len() >= 4 * 1024 * 1024)
                    }
                })
                .sum()
        }
        // The iroh store retains only metadata/outboards; the anchor is the sole payload inode.
        assert_eq!(large_files(&root.join("blobs")), 0);
        assert_eq!(large_files(&root.join("exports")), 1);
        std::fs::remove_dir_all(final_dir).unwrap();
        let node = Node::open(&root, true).await.unwrap();
        assert_eq!(node.read(id, bytes.len() as u64).await.unwrap(), bytes);
        node.export(id, &home.path().join("again.bin"))
            .await
            .unwrap();
        node.shutdown().await.unwrap();
        assert!(anchor.exists());
    }
    #[tokio::test]
    async fn two_local_nodes_transfer_and_reuse_verified_bytes() {
        tokio::time::timeout(Duration::from_secs(30), async {
            let a = tempfile::tempdir().unwrap();
            let b = tempfile::tempdir().unwrap();
            let seed = Node::open(a.path(), true).await.unwrap();
            let receiver = Node::open(b.path(), true).await.unwrap();
            assert!(
                seed.router
                    .endpoint()
                    .addr()
                    .ip_addrs()
                    .all(|addr| addr.ip().is_loopback())
            );
            let bytes = vec![42; 256 * 1024];
            let id = seed.import_bytes(&bytes).await.unwrap();
            receiver
                .fetch(id, &[seed.address().unwrap()], bytes.len() as u64, |_| {})
                .await
                .unwrap();
            assert_eq!(receiver.read(id, bytes.len() as u64).await.unwrap(), bytes);
            let mut cached = false;
            receiver
                .fetch(id, &[], bytes.len() as u64, |e| {
                    cached = matches!(e, Transfer::Cached)
                })
                .await
                .unwrap();
            assert!(cached);
            assert!(receiver.read(id, 10).await.is_err());
            receiver.shutdown().await.unwrap();
            seed.shutdown().await.unwrap();
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn fetch_waits_for_a_slow_handshake() {
        use iroh::protocol::ProtocolHandler;
        tokio::time::timeout(Duration::from_secs(30), async {
            let store = iroh_blobs::store::mem::MemStore::new();
            let bytes = vec![9; 64 * 1024];
            let tag = store.blobs().add_slice(&bytes).await.unwrap();
            let endpoint = Endpoint::builder(presets::Minimal)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .unwrap()
                .alpns(vec![iroh_blobs::ALPN.to_vec()])
                .bind()
                .await
                .unwrap();
            let addr = serde_json::to_string(&endpoint.addr()).unwrap();
            let protocol = BlobsProtocol::new(&store, None);
            let server = tokio::spawn({
                let endpoint = endpoint.clone();
                async move {
                    // Delaying the accept holds the handshake, as a relay round trip does.
                    let incoming = endpoint.accept().await.unwrap();
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    protocol.accept(incoming.await.unwrap()).await.unwrap();
                }
            });
            let b = tempfile::tempdir().unwrap();
            let receiver = Node::open(b.path(), true).await.unwrap();
            let id = ContentId::from_bytes(*tag.hash.as_bytes());
            receiver
                .fetch(id, &[addr], bytes.len() as u64, |_| {})
                .await
                .unwrap();
            assert_eq!(receiver.read(id, bytes.len() as u64).await.unwrap(), bytes);
            receiver.shutdown().await.unwrap();
            server.abort();
            endpoint.close().await;
        })
        .await
        .unwrap();
    }
    async fn bare_endpoint() -> (Endpoint, String) {
        let endpoint = Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![iroh_blobs::ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let addr = serde_json::to_string(&endpoint.addr()).unwrap();
        (endpoint, addr)
    }
    /// Serve a blob on a bare endpoint, closing the first `drop` connections before the request.
    async fn flaky_provider(
        bytes: &[u8],
        drop: usize,
    ) -> (String, ContentId, tokio::task::JoinHandle<usize>) {
        use iroh::protocol::ProtocolHandler;
        let store = iroh_blobs::store::mem::MemStore::new();
        let tag = store.blobs().add_slice(bytes).await.unwrap();
        let (endpoint, addr) = bare_endpoint().await;
        let server = tokio::spawn(async move {
            let protocol = BlobsProtocol::new(&store, None);
            let mut accepted = 0;
            while let Some(incoming) = endpoint.accept().await {
                let Ok(conn) = incoming.await else { continue };
                accepted += 1;
                if accepted <= drop {
                    conn.close(0u32.into(), b"network changed");
                } else {
                    let _ = protocol.accept(conn).await;
                    break;
                }
            }
            accepted
        });
        (addr, ContentId::from_bytes(*tag.hash.as_bytes()), server)
    }
    #[tokio::test]
    async fn fetch_resumes_after_a_dropped_connection() {
        tokio::time::timeout(Duration::from_secs(30), async {
            let bytes = vec![5; 256 * 1024];
            let (addr, id, server) = flaky_provider(&bytes, 1).await;
            let b = tempfile::tempdir().unwrap();
            let receiver = Node::open(b.path(), true).await.unwrap();
            receiver
                .fetch(id, &[addr], bytes.len() as u64, |_| {})
                .await
                .unwrap();
            assert_eq!(receiver.read(id, bytes.len() as u64).await.unwrap(), bytes);
            assert_eq!(server.await.unwrap(), 2);
            receiver.shutdown().await.unwrap();
        })
        .await
        .unwrap();
    }
    #[test]
    fn providers_that_brought_nothing_go_last_for_a_while() {
        let [a, b, c] = [1, 2, 3].map(|n| iroh::SecretKey::from_bytes(&[n; 32]).public());
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let order = |providers: &[EndpointId], failed: &[(EndpointId, u64)], now| {
            let failed = failed.iter().map(|(id, at)| (*id, after(*at))).collect();
            by_reliability(providers, &failed, after(now))
        };
        assert_eq!(order(&[a, b, c], &[], 0), [a, b, c]);
        assert_eq!(order(&[a, b, c], &[(a, 0)], 9), [b, c, a]);
        assert_eq!(order(&[a, b, c], &[(a, 5), (c, 1)], 9), [b, c, a]);
        assert_eq!(order(&[a, b], &[(a, 5), (b, 1)], 9), [b, a]);
        assert_eq!(order(&[a], &[(c, 1)], 9), [a]);
        assert!(order(&[], &[(a, 1)], 9).is_empty());
        // The first one had only been restarting: it comes back before the second one.
        assert_eq!(order(&[a, b], &[(a, 0)], 299), [b, a]);
        assert_eq!(order(&[a, b], &[(a, 0)], 300), [a, b]);
    }
    /// Accept connections and never answer a request, as a suspended seeder does.
    async fn silent_provider() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        let (endpoint, addr) = bare_endpoint().await;
        let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = accepted.clone();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Some(incoming) = endpoint.accept().await {
                if let Ok(connection) = incoming.await {
                    count.fetch_add(1, Ordering::SeqCst);
                    held.push(connection);
                }
            }
        });
        (addr, accepted)
    }
    #[tokio::test]
    async fn fetch_leaves_a_silent_provider_for_the_next_one() {
        tokio::time::timeout(Duration::from_secs(30), async {
            let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let seed = Node::open(a.path(), true).await.unwrap();
            let receiver = Node::open(b.path(), true).await.unwrap();
            let (silent, accepted) = silent_provider().await;
            let from = [silent, seed.address().unwrap()];
            // Long enough for a busy machine to answer: only the silent one may run out of it.
            let patience = Patience {
                stall: Duration::from_secs(4),
                ..PATIENCE
            };
            let first = seed.import_bytes(&[1; 64 * 1024]).await.unwrap();
            receiver
                .fetch_within(first, &from, 64 * 1024, |_| {}, patience)
                .await
                .unwrap();
            assert_eq!(accepted.load(Ordering::SeqCst), 1);
            // The next file starts with the provider that works.
            let second = seed.import_bytes(&[2; 64 * 1024]).await.unwrap();
            receiver
                .fetch_within(second, &from, 64 * 1024, |_| {}, patience)
                .await
                .unwrap();
            assert_eq!(accepted.load(Ordering::SeqCst), 1);
            receiver.shutdown().await.unwrap();
            seed.shutdown().await.unwrap();
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn a_provider_that_refuses_a_file_goes_behind_the_others() {
        tokio::time::timeout(Duration::from_secs(30), async {
            let homes = [(); 3].map(|()| tempfile::tempdir().unwrap());
            let closed = Node::restricted(homes[0].path(), true).await.unwrap();
            let open = Node::open(homes[1].path(), true).await.unwrap();
            let receiver = Node::open(homes[2].path(), true).await.unwrap();
            let id = open.import_bytes(&[3; 64 * 1024]).await.unwrap();
            closed.import_bytes(&[3; 64 * 1024]).await.unwrap();
            let from = [closed.address().unwrap(), open.address().unwrap()];
            receiver.fetch(id, &from, 64 * 1024, |_| {}).await.unwrap();
            let refused: Vec<_> = receiver
                .failures()
                .keys()
                .map(ToString::to_string)
                .collect();
            assert_eq!(refused, [closed.id()]);
            for node in [receiver, open, closed] {
                node.shutdown().await.unwrap();
            }
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn a_provider_cut_while_it_sends_keeps_its_place() {
        use iroh::protocol::ProtocolHandler;
        tokio::time::timeout(Duration::from_secs(30), async {
            // Far more than one stream may have in flight, so the cut always comes in time.
            let bytes = vec![7; 8 * 1024 * 1024];
            let store = iroh_blobs::store::mem::MemStore::new();
            store.blobs().add_slice(&bytes).await.unwrap();
            let (endpoint, first) = bare_endpoint().await;
            let (sending, connection) = tokio::sync::watch::channel(None);
            let restarted = tokio::spawn(async move {
                let connection = endpoint.accept().await.unwrap().await.unwrap();
                sending.send_replace(Some(connection.clone()));
                let _ = BlobsProtocol::new(&store, None).accept(connection).await;
                // Tell the receiver, as a worker that hands over does.
                endpoint.close().await;
            });
            let (second, id, served) = flaky_provider(&bytes, 0).await;
            let home = tempfile::tempdir().unwrap();
            let receiver = Node::open(home.path(), true).await.unwrap();
            receiver
                .fetch(id, &[first, second], bytes.len() as u64, |event| {
                    if let (Transfer::Progress(1..), Some(sending)) = (event, &*connection.borrow())
                    {
                        sending.close(0u32.into(), b"restarting");
                    }
                })
                .await
                .unwrap();
            assert!(receiver.failures().is_empty());
            receiver.shutdown().await.unwrap();
            restarted.await.unwrap();
            assert_eq!(served.await.unwrap(), 1, "the second one finished the file");
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn fetch_gives_up_when_attempts_bring_nothing() {
        tokio::time::timeout(Duration::from_secs(30), async {
            let bytes = vec![6; 64 * 1024];
            let (addr, id, server) = flaky_provider(&bytes, usize::MAX).await;
            let b = tempfile::tempdir().unwrap();
            let receiver = Node::open(b.path(), true).await.unwrap();
            let started = Instant::now();
            assert!(
                receiver
                    .fetch_within(
                        id,
                        &[addr],
                        bytes.len() as u64,
                        |_| {},
                        Patience {
                            total: Duration::from_secs(3),
                            ..PATIENCE
                        }
                    )
                    .await
                    .is_err()
            );
            assert!(started.elapsed() < Duration::from_secs(10));
            server.abort();
            receiver.shutdown().await.unwrap();
        })
        .await
        .unwrap();
    }
}

#[cfg(test)]
mod restricted_tests {
    use super::*;

    #[tokio::test]
    async fn an_upload_limit_covers_all_peers_together() {
        const SIZE: usize = 1024 * 1024;
        let homes = [(); 3].map(|()| tempfile::tempdir().unwrap());
        let limit = NonZeroU64::new(1_000_000);
        let sender = Node::seeder_with(homes[0].path(), true, None, limit)
            .await
            .unwrap();
        let [a, b] = [1, 2].map(|n| vec![n; SIZE]);
        let ids = [
            sender.import_bytes(&a).await.unwrap(),
            sender.import_bytes(&b).await.unwrap(),
        ];
        sender.share(HashSet::from(ids)).unwrap();
        let from = [sender.address().unwrap()];
        let mut receivers = Vec::new();
        for home in &homes[1..] {
            receivers.push(Node::open(home.path(), true).await.unwrap());
        }
        let started = Instant::now();
        let (first, second) = tokio::join!(
            receivers[0].fetch(ids[0], &from, SIZE as u64, |_| {}),
            receivers[1].fetch(ids[1], &from, SIZE as u64, |_| {}),
        );
        // 2 MiB at 1 MB/s for both peers together; one limit per peer would take half of it.
        let elapsed = started.elapsed();
        first.unwrap();
        second.unwrap();
        assert!(elapsed > Duration::from_millis(1_900), "{elapsed:?}");
        for node in receivers {
            node.shutdown().await.unwrap();
        }
        sender.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn a_paced_upload_delays_no_other_answer() {
        let homes = [(); 3].map(|()| tempfile::tempdir().unwrap());
        // Each chunk of this upload waits for more than a minute.
        let limit = NonZeroU64::new(200);
        let sender = Node::seeder_with(homes[0].path(), true, None, limit)
            .await
            .unwrap();
        let slow = sender.import_bytes(&[1; 256 * 1024]).await.unwrap();
        let private = sender.import_bytes(b"excluded").await.unwrap();
        sender.share(HashSet::from([slow])).unwrap();
        let from = [sender.address().unwrap()];
        let paced = Node::open(homes[1].path(), true).await.unwrap();
        let refused = Node::open(homes[2].path(), true).await.unwrap();
        let once = Patience {
            total: Duration::ZERO,
            ..PATIENCE
        };
        let (sending, sent) = tokio::sync::oneshot::channel();
        let mut sending = Some(sending);
        let upload = paced.fetch(slow, &from, 256 * 1024, |_| {
            sending.take().map(|sending| sending.send(()));
        });
        let asked = async {
            sent.await.unwrap();
            refused.fetch_within(private, &from, 64, |_| {}, once).await
        };
        tokio::select! {
            _ = upload => panic!("a paced upload cannot be over yet"),
            answer = tokio::time::timeout(Duration::from_secs(20), asked) => {
                assert!(answer.expect("the refusal waited for the upload").is_err());
            }
        }
        for node in [paced, refused, sender] {
            node.shutdown().await.unwrap();
        }
    }

    #[tokio::test]
    async fn a_peer_cannot_read_or_prove_an_unlisted_cached_blob() {
        let home = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let sender = Node::restricted(home.path(), true).await.unwrap();
        let receiver = Node::restricted(other.path(), true).await.unwrap();
        let available = sender.import_bytes(b"shared").await.unwrap();
        let private = sender.import_bytes(b"excluded").await.unwrap();
        let peers = [sender.address().unwrap()];
        let once = Patience {
            total: Duration::ZERO,
            ..PATIENCE
        };
        sender.share(HashSet::from([available])).unwrap();
        receiver
            .fetch_within(available, &peers, 64, |_| {}, once)
            .await
            .unwrap();
        assert_eq!(receiver.read(available, 64).await.unwrap(), b"shared");
        assert!(
            receiver
                .fetch_within(private, &peers, 64, |_| {}, once)
                .await
                .is_err()
        );
        assert!(!receiver.has(private).await.unwrap());
        assert!(sender.prove(private, 0).await.is_err());
        assert!(sender.prove(available, 0).await.is_ok());
        receiver.shutdown().await.unwrap();
        sender.shutdown().await.unwrap();
    }
}
