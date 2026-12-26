use crate::{
    Client, DownloadOptions, Error, Event, Manifest, ModelName, OFFICIAL_SOURCE,
    OFFICIAL_SOURCE_KEY,
};
fn reserve(used: u64, manifest: &Manifest, limit: u64) -> Result<u64, Error> {
    manifest.files.iter().try_fold(used, |sum, file| {
        sum.checked_add(file.size)
            .filter(|&n| n <= limit)
            .ok_or_else(|| Error::Invalid("seedbox logical quota exceeded".into()))
    })
}
impl Client {
    /// Replicate a bounded operator allowlist. The official key is pinned even after local alias changes.
    /// Older installations count towards the quota and are never silently deleted.
    pub async fn replicate(
        &self,
        models: &[String],
        limit: u64,
        mut emit: impl FnMut(Event),
    ) -> Result<usize, Error> {
        let source = self.source(OFFICIAL_SOURCE)?;
        if !source.enabled
            || source.public_key.to_string() != OFFICIAL_SOURCE_KEY
            || self.sources().len() != 1
        {
            return Err(Error::Invalid(
                "replication requires an isolated home with only the official source enabled"
                    .into(),
            ));
        }
        if models.is_empty() || models.len() > 100 || limit == 0 {
            return Err(Error::Invalid(
                "supply 1–100 models and a nonzero quota".into(),
            ));
        }
        let models = models
            .iter()
            .map(|name| name.parse::<ModelName>())
            .collect::<Result<Vec<_>, _>>()?;
        self.sync(Some(OFFICIAL_SOURCE), &mut emit).await?;
        self.replicate_snapshot(models, limit, &[], emit).await
    }

    async fn replicate_snapshot(
        &self,
        models: Vec<ModelName>,
        limit: u64,
        from: &[String],
        mut emit: impl FnMut(Event),
    ) -> Result<usize, Error> {
        let catalog = self.all_entries(Some(OFFICIAL_SOURCE))?;
        let approved: std::collections::BTreeSet<_> = catalog.iter().map(|h| h.id).collect();
        let latest: std::collections::BTreeMap<_, _> = tornad_core::select_latest(catalog)
            .into_iter()
            .map(|h| (h.entry.manifest.name.key(), h))
            .collect();
        let installed = self.list()?;
        let mut used = 0;
        let mut ids = std::collections::BTreeSet::new();
        let mut incomplete = std::collections::BTreeSet::new();
        for entry in installed {
            if !approved.contains(&entry.id)
                || !models.iter().any(|m| m.key() == entry.manifest.name.key())
            {
                return Err(Error::Invalid(
                    "unrelated installation in seedbox home".into(),
                ));
            }
            used = reserve(used, &entry.manifest, limit)?;
            if entry.files.is_none() {
                ids.insert(entry.id);
            } else {
                incomplete.insert(entry.id);
            }
        }
        let mut total = 0;
        let mut failed = false;
        for model in models {
            let result = async {
                let hit = latest
                    .get(&model.key())
                    .ok_or_else(|| Error::Invalid("no approved release".into()))?;
                if ids.contains(&hit.id) {
                    return Ok::<_, Error>(());
                }
                let next = if incomplete.contains(&hit.id) {
                    used // counted whole
                } else {
                    reserve(used, &hit.entry.manifest, limit)?
                };
                // Everything, also where someone got only a few files before.
                let options = DownloadOptions {
                    only: Some(OFFICIAL_SOURCE),
                    from,
                    files: Some(&["*".into()]),
                    ..DownloadOptions::default()
                };
                let id = format!("tornad:{}", hit.id);
                self.download(&id, options, std::future::pending(), &mut emit)
                    .await?;
                ids.insert(hit.id);
                used = next;
                total += 1;
                Ok(())
            }
            .await;
            if let Err(e) = result {
                failed = true;
                emit(Event::Warning {
                    message: format!("{model}: {e}"),
                });
            }
        }
        if failed {
            return Err(Error::Invalid("some models could not be replicated".into()));
        }
        Ok(total)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn a_replica_serves_identical_bytes_after_the_publisher_leaves() {
        use crate::{ContentId, Paths, Source};
        let tmp = tempfile::tempdir().unwrap();
        let open = |name: &str| Client::open(Paths::at(&tmp.path().join(name)), true).unwrap();
        let mut author = open("author");
        let mut replica = open("replica");
        let mut reader = open("reader");
        let dir = tmp.path().join("models");
        std::fs::create_dir_all(dir.join("tiny")).unwrap();
        std::fs::write(dir.join("tiny/data.gguf"), b"GGUF12345").unwrap();
        let path = author.publisher_key("studio", true).unwrap();
        let catalog = author
            .publish_directory("studio", &path, &dir, Some("mit"), |_| {})
            .await
            .unwrap();
        let key = author.invitation("studio").unwrap().key;
        for node in [&mut replica, &mut reader] {
            // Inject an offline test snapshot only at the internal boundary. The public
            // replication command rejects this non-official signer before discovery.
            node.config.sources = vec![Source {
                name: OFFICIAL_SOURCE.into(),
                public_key: key,
                enabled: true,
                priority: 0,
            }];
            node.import_snapshot(OFFICIAL_SOURCE, &catalog.packet, &catalog.snapshot)
                .unwrap();
        }
        let name = "studio/tiny";
        assert!(replica.replicate(&[name.into()], 8, |_| {}).await.is_err());
        let models = || vec![name.parse().unwrap()];
        assert!(
            replica
                .replicate_snapshot(models(), 8, &[], |_| {})
                .await
                .is_err()
        );
        assert!(replica.list().unwrap().is_empty());
        async fn share(
            client: &Client,
            mut tx: Option<tokio::sync::oneshot::Sender<String>>,
            done: tokio::sync::oneshot::Receiver<()>,
        ) {
            client
                .seed(
                    &[],
                    None,
                    async {
                        let _ = done.await;
                    },
                    |e| {
                        if let Event::Serving { address, .. } = e
                            && let Some(tx) = tx.take()
                        {
                            let _ = tx.send(address);
                        }
                    },
                )
                .await
                .unwrap();
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (stop, done) = tokio::sync::oneshot::channel();
        let pull = async {
            let address = rx.await.unwrap();
            assert_eq!(
                replica
                    .replicate_snapshot(models(), 9, &[address], |_| {})
                    .await
                    .unwrap(),
                1
            );
            stop.send(()).unwrap();
        };
        tokio::join!(share(&author, Some(tx), done), pull);
        drop(author);
        assert_eq!(
            replica
                .replicate_snapshot(models(), 9, &[], |_| {})
                .await
                .unwrap(),
            0
        );
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (stop, done) = tokio::sync::oneshot::channel();
        let download = async {
            let address = rx.await.unwrap();
            let result = reader
                .get(name, Some(OFFICIAL_SOURCE), &[address], None, |_| {})
                .await
                .unwrap();
            assert_eq!(
                std::fs::read(result.path.join("data.gguf")).unwrap(),
                b"GGUF12345"
            );
            assert_eq!(result.manifest.files[0].hash, ContentId::of(b"GGUF12345"));
            stop.send(()).unwrap();
        };
        tokio::join!(share(&replica, Some(tx), done), download);
    }
    #[test]
    fn exact_limit_is_allowed_and_wraparound_rejected() {
        let m = Manifest {
            v: 1,
            name: "studio/tiny".parse().unwrap(),
            version: "v1".into(),
            description: String::new(),
            license: "mit".into(),
            files: vec![crate::ModelFile {
                path: "a".into(),
                size: 3,
                hash: crate::ContentId::of(b"abc"),
            }],
            upstream: None,
        };
        assert_eq!(reserve(7, &m, 10).unwrap(), 10);
        assert!(reserve(8, &m, 10).is_err());
        assert!(reserve(u64::MAX, &m, u64::MAX).is_err());
    }
}
