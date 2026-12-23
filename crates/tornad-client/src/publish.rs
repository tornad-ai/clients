//! Publish to a site that implements docs/push.md: sign in from the browser once, then push
//! manifests whose files stay in this node's store and are served from here.
use crate::mirror::{collect, metadata, readme_card, report_entries};
use crate::{Client, Error, Event, Refused, retain};
use serde::{Deserialize, Serialize};
use std::{
    future::Future,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
use tornad_core::{ContentId, Manifest, ModelMetadata};
use tornad_net::Node;

/// What `login` saved: the site, the namespace pushes default to, and a push token.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    /// Site origin, such as `https://tornad.ai`.
    pub site: String,
    /// The signed-in account's namespace.
    pub namespace: String,
    #[serde(rename = "token")]
    secret: String,
}
/// The code a person approves in the browser.
#[derive(Debug, Serialize)]
pub struct DeviceCode {
    /// Code to type or check on the page, such as `BCDF-GHJK`.
    pub user_code: String,
    /// Page that approves the code.
    pub verification_uri: String,
    /// The same page with the code filled in.
    pub verification_uri_complete: String,
}
/// The site's answer to one manifest.
#[derive(Debug, Serialize, Deserialize)]
pub struct Published {
    /// Content id the site computed; push checks it equals the local one.
    pub id: ContentId,
    /// Model page.
    pub url: String,
    /// False when these exact bytes were already published.
    pub created: bool,
}
/// A pushed model directory.
#[derive(Debug, Serialize)]
pub struct Pushed {
    /// `namespace/model`.
    pub name: String,
    /// The site's answer.
    pub published: Published,
    /// Files left out by the format policy.
    pub refused: Vec<Refused>,
}
/// Counts for one report push.
#[derive(Debug, Default, Serialize)]
pub struct PushSummary {
    /// New versions.
    pub created: usize,
    /// Versions the site already had.
    pub unchanged: usize,
    /// Entries the site refused; each one is reported as a warning.
    pub failed: usize,
}
#[derive(Deserialize)]
struct Start {
    device_code: String,
    user_code: String,
    verification_uri: String,
    verification_uri_complete: String,
    expires_in: u64,
    interval: u64,
}
#[derive(Deserialize)]
struct Approved {
    token: String,
    namespace: String,
}

pub(crate) fn http() -> Result<reqwest::Client, Error> {
    // reqwest is built without a crypto provider; ring is the one iroh already uses.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(concat!("tornad/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| Error::Invalid(format!("cannot start an HTTP client: {e}")))
}
fn unreachable(site: &str, e: reqwest::Error) -> Error {
    Error::Invalid(format!("cannot reach {site}: {e}"))
}
/// The site's problem `detail`, or the status when the body has none.
async fn refusal(response: reqwest::Response) -> Error {
    let status = response.status();
    let detail = response
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v["detail"].as_str().map(str::to_string));
    Error::Invalid(detail.unwrap_or_else(|| format!("the site answered {status}")))
}
/// A version label derived from the files, so pushing the same files twice is a no-op
/// and changed files always get a new version.
pub(crate) fn content_version(files: &[tornad_core::ModelFile]) -> String {
    let mut hasher = blake3::Hasher::new();
    for f in files {
        hasher.update(format!("{}\0{}\0{}\n", f.path, f.size, f.hash).as_bytes());
    }
    hasher.finalize().to_hex()[..12].to_string()
}

impl Client {
    fn credentials_path(&self) -> std::path::PathBuf {
        self.paths.config.join("credentials.json")
    }
    /// The saved sign-in, if any.
    pub fn credentials(&self) -> Result<Option<Credentials>, Error> {
        match std::fs::read(self.credentials_path()) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    /// Open the file the sign-in is written to. `login` calls this before showing a code,
    /// because the site hands the token out once and a refused write would lose it.
    fn credentials_file(&self) -> Result<(std::fs::File, std::path::PathBuf), Error> {
        let dir = &self.paths.config;
        let partial = self.credentials_path().with_extension("json.partial");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        std::fs::create_dir_all(dir)
            .and_then(|()| options.open(&partial))
            .map(|file| (file, partial))
            .map_err(|e| {
                Error::Invalid(format!(
                    "cannot save the sign-in in {}: {e}; pass --home to use another directory",
                    dir.display()
                ))
            })
    }
    fn save_credentials(&self, credentials: &Credentials) -> Result<(), Error> {
        let (mut file, partial) = self.credentials_file()?;
        file.write_all(&serde_json::to_vec_pretty(credentials)?)?;
        file.sync_all()?;
        std::fs::rename(partial, self.credentials_path())?;
        Ok(())
    }
    /// Sign in from the browser: `show` displays the code, then this waits for approval
    /// and saves a push token made for this device.
    pub async fn login(
        &self,
        site: &str,
        device: &str,
        show: impl FnOnce(&DeviceCode),
    ) -> Result<Credentials, Error> {
        let site = site.trim_end_matches('/');
        let (_, partial) = self.credentials_file()?;
        std::fs::remove_file(partial)?;
        let http = http()?;
        let response = http
            .post(format!("{site}/v1/auth/device"))
            .json(&serde_json::json!({ "name": device }))
            .send()
            .await
            .map_err(|e| unreachable(site, e))?;
        if !response.status().is_success() {
            return Err(refusal(response).await);
        }
        let start: Start = response.json().await.map_err(|e| unreachable(site, e))?;
        show(&DeviceCode {
            user_code: start.user_code,
            verification_uri: start.verification_uri,
            verification_uri_complete: start.verification_uri_complete,
        });
        let deadline = Instant::now() + Duration::from_secs(start.expires_in);
        loop {
            tokio::time::sleep(Duration::from_secs(start.interval.max(1))).await;
            if Instant::now() > deadline {
                return Err(Error::Invalid(
                    "the code expired; run tornad login again".into(),
                ));
            }
            let response = http
                .post(format!("{site}/v1/auth/device/token"))
                .json(&serde_json::json!({ "device_code": start.device_code }))
                .send()
                .await
                .map_err(|e| unreachable(site, e))?;
            match response.status().as_u16() {
                202 => continue,
                200 => {
                    let approved: Approved =
                        response.json().await.map_err(|e| unreachable(site, e))?;
                    let credentials = Credentials {
                        site: site.into(),
                        namespace: approved.namespace,
                        secret: approved.token,
                    };
                    self.save_credentials(&credentials)?;
                    return Ok(credentials);
                }
                _ => return Err(refusal(response).await),
            }
        }
    }
    fn signed_in(&self) -> Result<Credentials, Error> {
        self.credentials()?
            .ok_or_else(|| Error::Invalid("not signed in; run tornad login first".into()))
    }
    /// Publish a model directory under `name` (default `<namespace>/<directory name>`), then
    /// serve its files from this node until `until` completes.
    pub async fn push(
        &self,
        dir: &Path,
        name: Option<&str>,
        license: Option<&str>,
        until: impl Future<Output = ()>,
        mut emit: impl FnMut(Event),
    ) -> Result<Pushed, Error> {
        let credentials = self.signed_in()?;
        let name = match name {
            Some(name) => name.to_string(),
            None => {
                let dir = std::fs::canonicalize(dir)?;
                let base = dir.file_name().unwrap_or_default().to_string_lossy();
                format!("{}/{base}", credentials.namespace)
            }
        };
        let card = readme_card(dir);
        let license = license
            .map(str::to_string)
            .or_else(|| card.license.clone())
            .ok_or_else(|| {
                Error::Invalid(
                    "the README declares no license; pass --license, such as apache-2.0 or other"
                        .into(),
                )
            })?;
        let (kept, refused) = collect(dir)?;
        for r in &refused {
            emit(Event::Warning {
                message: format!("left out {}: {}", r.path, r.reason),
            });
        }
        if kept.is_empty() {
            return Err(Error::Invalid(format!(
                "{} has no file in a format tornad publishes",
                dir.display()
            )));
        }
        let size = kept.iter().try_fold(0u64, |sum, (_, file)| {
            Ok::<_, Error>(sum + std::fs::metadata(file)?.len())
        })?;
        let limit = self.paths.upload_limit()?;
        let node = Node::restricted_with(&self.paths.node(), self.local_only, limit).await?;
        let result = async {
            emit(Event::Started {
                name: name.clone(),
                size,
            });
            let mut files = Vec::new();
            for (path, file) in &kept {
                files.push(retain(&node, path, file).await?);
            }
            emit(Event::Finished { name: name.clone() });
            let manifest = Manifest {
                v: 1,
                name: name.parse()?,
                version: content_version(&files),
                license,
                description: String::new(),
                files,
                upstream: None,
            };
            let bytes = manifest.bytes()?;
            // Peers resolve the id to these bytes, so the manifest is served beside the files.
            let id = node.import_bytes(&bytes).await?;
            let published = self
                .send(
                    &credentials,
                    &manifest,
                    &bytes,
                    &metadata(&manifest, card),
                    &[node.id().parse()?],
                    None,
                )
                .await?;
            if published.id != id {
                return Err(Error::Invalid(format!(
                    "the site computed {} for manifest {id}",
                    published.id
                )));
            }
            node.share(
                std::iter::once(id)
                    .chain(manifest.files.iter().map(|f| f.hash))
                    .collect(),
            )?;
            emit(Event::Published {
                name: name.clone(),
                id: id.to_string(),
                url: published.url.clone(),
                created: published.created,
            });
            if !self.local_only {
                node.online().await;
            }
            emit(Event::Serving {
                id: node.id(),
                address: node.address()?,
            });
            until.await;
            Ok(Pushed {
                name,
                published,
                refused,
            })
        }
        .await;
        node.shutdown().await?;
        result
    }
    /// Publish every mirrored entry of a `tornad mirror` report. The files are already in
    /// the store; entries the site refuses are counted and reported, not fatal.
    pub async fn push_report(
        &self,
        report: &Path,
        mut emit: impl FnMut(Event),
    ) -> Result<PushSummary, Error> {
        let credentials = self.signed_in()?;
        let mut summary = PushSummary::default();
        for entry in report_entries(report)? {
            let bytes = entry.manifest.bytes()?;
            let metadata = entry.metadata.clone().unwrap_or_default();
            match self
                .send(
                    &credentials,
                    &entry.manifest,
                    &bytes,
                    &metadata,
                    &entry.providers,
                    None,
                )
                .await
            {
                Ok(published) if published.created => summary.created += 1,
                Ok(_) => summary.unchanged += 1,
                Err(e) => {
                    summary.failed += 1;
                    emit(Event::Warning {
                        message: format!("{}: {e}", entry.manifest.name),
                    });
                }
            }
        }
        Ok(summary)
    }
    /// Submit the exact saved entry to a site. Never repack or rename a release.
    pub async fn submit_release(
        &self,
        alias: &str,
        model: &str,
        key_file: &Path,
    ) -> Result<Published, Error> {
        let secret = crate::read_source_key(key_file)?;
        let key = ContentId::from_bytes(crate::public_key(&secret));
        let source = self.source(alias)?;
        if !source.enabled || source.public_key != key || secret == tornad_core::FIXTURE_SECRET {
            return Err(Error::Invalid(
                "the signing key must own this enabled source".into(),
            ));
        }
        let hit = self.info(model, Some(alias))?;
        let bytes = hit.entry.manifest.bytes()?;
        let pointer = self
            .saved_pointer(source)?
            .ok_or_else(|| Error::Invalid("sync the source first".into()))?;
        let path = self
            .paths
            .snapshots()
            .join(format!("{}.sqlite", pointer.catalog));
        if ContentId::of(&std::fs::read(path)?) != pointer.catalog {
            return Err(Error::Invalid(
                "saved catalog differs from the signed snapshot".into(),
            ));
        }
        let signature = tornad_core::sign_release(hit.id, &secret);
        let result = self
            .send(
                &self.signed_in()?,
                &hit.entry.manifest,
                &bytes,
                &hit.entry.metadata.clone().unwrap_or_default(),
                &hit.entry.providers,
                Some((key, signature)),
            )
            .await?;
        if result.id != hit.id {
            return Err(Error::Invalid(
                "site returned a different manifest id".into(),
            ));
        }
        Ok(result)
    }

    /// POST one manifest, waiting out rate limits.
    async fn send(
        &self,
        credentials: &Credentials,
        manifest: &Manifest,
        bytes: &[u8],
        metadata: &ModelMetadata,
        providers: &[ContentId],
        proof: Option<(ContentId, String)>,
    ) -> Result<Published, Error> {
        let site = &credentials.site;
        let mut body = serde_json::json!({
            "manifest": std::str::from_utf8(bytes)
                .map_err(|_| Error::Invalid("manifest is not UTF-8".into()))?,
            "tags": metadata.tags,
            "formats": metadata.formats,
            // The nodes holding the bytes: the site lists them so anyone can download.
            "providers": providers,
        });
        if let Some((key, signature)) = proof {
            body["source_key"] = serde_json::to_value(key)?;
            body["source_signature"] = signature.into();
        }
        if let Some(task) = metadata.task {
            body["task"] = serde_json::to_value(task)?;
        }
        if let Some(readme) = &metadata.readme_path {
            body["readme_path"] = readme.as_str().into();
        }
        let url = format!("{site}/v1/models/{}/versions", manifest.name);
        let http = http()?;
        for _ in 0..10 {
            let response = http
                .post(&url)
                .bearer_auth(&credentials.secret)
                .json(&body)
                .send()
                .await
                .map_err(|e| unreachable(site, e))?;
            match response.status().as_u16() {
                200 | 201 => return response.json().await.map_err(|e| unreachable(site, e)),
                429 => {
                    let wait = response
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok()?.parse().ok())
                        .unwrap_or(5u64);
                    tokio::time::sleep(Duration::from_secs(wait.clamp(1, 120))).await;
                }
                _ => return Err(refusal(response).await),
            }
        }
        Err(Error::Invalid(format!("{site} kept rate-limiting pushes")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_push_shares_within_the_upload_limit() {
        let home = tempfile::tempdir().unwrap();
        let client = Client::open(crate::Paths::at(&home.path().join("home")), true).unwrap();
        let mut weights = b"GGUF".to_vec();
        weights.resize(4 * 1024 * 1024, 7);
        let model = home.path().join("Model");
        std::fs::create_dir(&model).unwrap();
        std::fs::write(model.join("weights.gguf"), &weights).unwrap();
        // Two seconds for this file.
        let limit = std::num::NonZeroU64::new(weights.len() as u64 / 2);
        client.set_upload_limit(limit).unwrap();
        let site = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let credentials = Credentials {
            site: format!("http://{}", site.local_addr().unwrap()),
            namespace: "demo".into(),
            secret: "token".into(),
        };
        let credentials = serde_json::to_vec(&credentials).unwrap();
        std::fs::write(client.credentials_path(), credentials).unwrap();

        let files = vec![tornad_core::ModelFile {
            path: "weights.gguf".into(),
            size: weights.len() as u64,
            hash: ContentId::of(&weights),
        }];
        let manifest = Manifest {
            v: 1,
            name: "demo/Model".parse().unwrap(),
            version: content_version(&files),
            license: "MIT".into(),
            description: String::new(),
            files,
            upstream: None,
        };
        let id = manifest.id().unwrap();
        let reply = serde_json::json!({ "id": id, "url": "http://site.example", "created": true });
        let (ready, address) = tokio::sync::oneshot::channel();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let mut ready = Some(ready);
        let until = async { drop(stopped.await) };
        let push = client.push(&model, None, Some("MIT"), until, |event| {
            if let Event::Serving { address, .. } = event {
                ready.take().unwrap().send(address).unwrap();
            }
        });
        let receive = async {
            crate::report::tests::exchange(&site, &reply.to_string()).await;
            let from = [address.await.unwrap()];
            let peer = tempfile::tempdir().unwrap();
            let node = Node::open(peer.path(), true).await.unwrap();
            let started = std::time::Instant::now();
            let file = &manifest.files[0];
            node.fetch(file.hash, &from, file.size, |_| {})
                .await
                .unwrap();
            let elapsed = started.elapsed();
            assert!(elapsed.as_millis() > 1_800, "{elapsed:?}");
            node.shutdown().await.unwrap();
            drop(stop);
        };
        let (pushed, ()) = tokio::join!(push, receive);
        pushed.unwrap();
    }

    #[test]
    fn versions_follow_the_files() {
        let file = |path: &str, byte: u8| tornad_core::ModelFile {
            path: path.into(),
            size: 1,
            hash: ContentId::from_bytes([byte; 32]),
        };
        let a = content_version(&[file("a.safetensors", 1)]);
        assert_eq!(a.len(), 12);
        assert_eq!(a, content_version(&[file("a.safetensors", 1)]));
        assert_ne!(a, content_version(&[file("a.safetensors", 2)]));
        assert_ne!(a, content_version(&[file("b.safetensors", 1)]));
    }
}
