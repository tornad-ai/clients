#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Seed lifecycle and frontend cancellation using real loopback transfers.
use std::{future::Future, path::Path, time::Duration};
use tornad_client::{
    Client, ContentId, Entry, Event, Installed, Manifest, MirrorLine, ModelFile, Paths, Source,
};
use tornad_net::Node;

#[tokio::test]
async fn installed_models_can_be_reseeded_and_cancelled_cleanly() {
    tokio::time::timeout(Duration::from_secs(30), async {
        let origin_home = tempfile::tempdir().unwrap();
        let client_home = tempfile::tempdir().unwrap();
        let receiver_home = tempfile::tempdir().unwrap();
        let origin = Node::open(origin_home.path(), true).await.unwrap();
        let content = vec![23; 4 * 1024 * 1024];
        let hash = origin.import_bytes(&content).await.unwrap();
        let manifest = Manifest {
            v: 1,
            name: "Demo/Seed".parse().unwrap(),
            version: "1".into(),
            license: "MIT".into(),
            description: String::new(),
            files: vec![ModelFile {
                path: "file.gguf".into(),
                size: content.len() as u64,
                hash,
            }],
            upstream: None,
        };
        let id = origin
            .import_bytes(&manifest.bytes().unwrap())
            .await
            .unwrap();
        let client = Client::open(Paths::at(client_home.path()), true).unwrap();
        client
            .get(
                &id.share_id(),
                None,
                &[origin.address().unwrap()],
                None,
                |_| {},
            )
            .await
            .unwrap();
        origin.shutdown().await.unwrap();
        assert_eq!(client.list().unwrap()[0].shared, Some(true));
        client.set_model_sharing(id, false).unwrap();
        assert!(
            client
                .seed(&[id.share_id()], None, std::future::ready(()), |_| {})
                .await
                .is_err()
        );
        client.set_model_sharing(id, true).unwrap();
        assert!(
            client
                .set_model_sharing(ContentId::of(b"missing"), true)
                .is_err()
        );
        // Two seconds for this file, so that sharing visibly follows the saved limit.
        let limit = std::num::NonZeroU64::new(content.len() as u64 / 2);
        client.set_upload_limit(limit).unwrap();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let mut ready_tx = Some(ready_tx);
        let serving = client.seed(
            &[],
            None,
            async {
                let _ = stop_rx.await;
            },
            |event| {
                if let Event::Serving { address, .. } = event
                    && let Some(tx) = ready_tx.take()
                {
                    let _ = tx.send(address);
                }
            },
        );
        let receiving = async {
            let address = ready_rx.await.unwrap();
            let node = Node::open(receiver_home.path(), true).await.unwrap();
            let started = std::time::Instant::now();
            node.fetch(hash, &[address], content.len() as u64, |_| {})
                .await
                .unwrap();
            let elapsed = started.elapsed();
            assert!(elapsed.as_millis() > 1_800, "{elapsed:?}");
            assert_eq!(
                ContentId::of(&node.read(hash, content.len() as u64).await.unwrap()),
                hash
            );
            node.shutdown().await.unwrap();
            stop_tx.send(()).unwrap();
        };
        let (result, ()) = tokio::join!(serving, receiving);
        result.unwrap();
        fn payload_files(root: &std::path::Path) -> usize {
            std::fs::read_dir(root)
                .unwrap()
                .map(|e| {
                    let e = e.unwrap();
                    let meta = e.metadata().unwrap();
                    if meta.is_dir() {
                        payload_files(&e.path())
                    } else {
                        usize::from(meta.len() >= 4 * 1024 * 1024)
                    }
                })
                .sum()
        }
        assert_eq!(
            payload_files(&client_home.path().join("data/node/blobs")),
            0,
            "reseeding must not recreate an owned payload copy"
        );
        // The store is closed and immediately reusable after cancellation.
        let node = Node::open(&client_home.path().join("data/node"), true)
            .await
            .unwrap();
        node.shutdown().await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn reseeding_rebuilds_a_deleted_cache_without_copying_installed_weights() {
    let origin_home = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let origin = Node::open(origin_home.path(), true).await.unwrap();
    let bytes = vec![47; 2 * 1024 * 1024];
    let hash = origin.import_bytes(&bytes).await.unwrap();
    let manifest = Manifest {
        v: 1,
        name: "Demo/Rebuild".parse().unwrap(),
        version: "v1".into(),
        license: "MIT".into(),
        description: String::new(),
        upstream: None,
        files: vec![ModelFile {
            path: "weights.bin".into(),
            size: bytes.len() as u64,
            hash,
        }],
    };
    let id = origin
        .import_bytes(&manifest.bytes().unwrap())
        .await
        .unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let installed = client
        .get(
            &id.share_id(),
            None,
            &[origin.address().unwrap()],
            None,
            |_| {},
        )
        .await
        .unwrap();
    origin.shutdown().await.unwrap();
    std::fs::remove_dir_all(home.path().join("data/node")).unwrap();
    let (stop, done) = tokio::sync::oneshot::channel();
    let mut stop = Some(stop);
    client
        .seed(&[], None, async { done.await.unwrap() }, |event| {
            if let Event::Serving { .. } = event {
                stop.take().unwrap().send(()).unwrap();
            }
        })
        .await
        .unwrap();
    let anchor = home.path().join("data/node/exports").join(hash.to_string());
    assert!(anchor.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let a = std::fs::metadata(anchor).unwrap();
        let b = std::fs::metadata(installed.path.join("weights.bin")).unwrap();
        assert_eq!((a.dev(), a.ino()), (b.dev(), b.ino()));
    }
    #[cfg(not(unix))]
    assert!(installed.path.join("weights.bin").is_file());
    let node = Node::open(&home.path().join("data/node"), true)
        .await
        .unwrap();
    assert_eq!(node.read(hash, bytes.len() as u64).await.unwrap(), bytes);
    node.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancelled_start_never_announces_and_releases_the_store() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    client
        .seed(&[], None, std::future::ready(()), |event| {
            assert!(!matches!(event, Event::Serving { .. }));
        })
        .await
        .unwrap();
    // Opening a store that is still in use would wait.
    let released = async || {
        let root = home.path().join("data/node");
        let node = tokio::time::timeout(Duration::from_secs(SOON), Node::open(&root, true));
        node.await.unwrap().unwrap().shutdown().await.unwrap();
    };
    released().await;

    // The same for a download that still waits for the manifest.
    let origin = Origin::new().await;
    let from = [origin.node.address().unwrap()];
    origin.node.shutdown().await.unwrap();
    let (id, stop) = (
        ContentId::of(b"unknown").share_id(),
        tokio::task::yield_now(),
    );
    let stopped = client.get_until(&id, None, &from, None, stop, |_| {}).await;
    assert!(matches!(stopped, Err(tornad_client::Error::Cancelled)));
    released().await;
}

/// A throwaway peer that offers one-file models.
struct Origin {
    node: Node,
    _home: tempfile::TempDir,
}

impl Origin {
    async fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let node = Node::open(home.path(), true).await.unwrap();
        Self { node, _home: home }
    }
    async fn offer(&self, name: &str, version: &str, bytes: &[u8]) -> ContentId {
        let manifest = Manifest {
            v: 1,
            name: name.parse().unwrap(),
            version: version.into(),
            license: "MIT".into(),
            description: String::new(),
            files: vec![ModelFile {
                path: "weights.bin".into(),
                size: bytes.len() as u64,
                hash: self.node.import_bytes(bytes).await.unwrap(),
            }],
            upstream: None,
        };
        let manifest = manifest.bytes().unwrap();
        self.node.import_bytes(&manifest).await.unwrap()
    }
    /// Download the model as a user would.
    async fn get(&self, client: &Client, id: ContentId, output: Option<&Path>) -> Installed {
        let (id, from) = (id.share_id(), [self.node.address().unwrap()]);
        let got = client.get(&id, None, &from, output, |_| {}).await;
        got.unwrap()
    }
}

async fn install(client: &Client, name: &str, bytes: &[u8]) -> Installed {
    let origin = Origin::new().await;
    let id = origin.offer(name, "1", bytes).await;
    let entry = origin.get(client, id, None).await;
    origin.node.shutdown().await.unwrap();
    entry
}

/// Seconds a slow machine may need, and seconds without an answer that count as a refusal.
const SOON: u64 = 30;
const REFUSED: u64 = 1;

/// Whether a new peer gets `id` from `address` in time.
async fn received(address: String, id: ContentId, seconds: u64) -> bool {
    let home = tempfile::tempdir().unwrap();
    let reader = Node::open(home.path(), true).await.unwrap();
    let from = [address];
    let asked = reader.fetch(id, &from, 1 << 20, |_| {});
    let _ = tokio::time::timeout(Duration::from_secs(seconds), asked).await;
    let has = reader.has(id).await.unwrap();
    reader.shutdown().await.unwrap();
    has
}

/// Run `during` with the seeder's address once it serves, then stop it. Returns its warnings.
async fn while_serving<F: Future<Output = ()>>(
    client: &Client,
    during: impl FnOnce(String) -> F,
) -> Result<Vec<String>, tornad_client::Error> {
    while_serving_report(client, None, during).await
}

async fn while_serving_report<F: Future<Output = ()>>(
    client: &Client,
    report: Option<&Path>,
    during: impl FnOnce(String) -> F,
) -> Result<Vec<String>, tornad_client::Error> {
    let (ready, address) = tokio::sync::oneshot::channel();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let (mut ready, mut warnings) = (Some(ready), Vec::new());
    let log = &mut warnings;
    let serving = client.seed(
        &[],
        report,
        async { drop(stopped.await) },
        move |event| match event {
            Event::Serving { address, .. } => ready.take().unwrap().send(address).unwrap(),
            Event::Warning { message } => log.push(message),
            _ => {}
        },
    );
    let work = async {
        // A seeder that fails to start drops the sender.
        if let Ok(address) = address.await {
            during(address).await;
        }
        drop(stop);
    };
    let (served, ()) = tokio::join!(serving, work);
    served.map(|()| warnings)
}

/// Nothing is wrong, and a new peer gets the file.
async fn assert_shared(client: &Client, file: &ModelFile) {
    let warnings = while_serving(client, async |address| {
        assert!(received(address, file.hash, SOON).await);
    });
    assert_eq!(warnings.await.unwrap(), [""; 0]);
}

/// The store links to files of this size. It has its own copy of small ones.
fn weights(byte: u8) -> Vec<u8> {
    vec![byte; 64 * 1024]
}

/// Save as an editor that writes a new file, then gives it the old name.
fn replace(file: &Path, bytes: &[u8]) {
    std::fs::remove_file(file).unwrap();
    std::fs::write(file, bytes).unwrap();
}

#[tokio::test]
async fn a_model_changed_by_hand_does_not_stop_the_others() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let deleted = install(&client, "Demo/Deleted", b"deleted weights").await;
    let edited = install(&client, "Demo/Edited", b"original weights").await;
    let kept = install(&client, "Demo/Kept", b"kept weights").await;
    std::fs::remove_dir_all(&deleted.path).unwrap();
    // Same length, so that only the hash can tell.
    std::fs::write(edited.path.join("weights.bin"), b"modified weights").unwrap();

    let mut warnings = while_serving(&client, async |address| {
        let hash = |model: &Installed| model.manifest.files[0].hash;
        assert!(received(address.clone(), hash(&kept), SOON).await);
        assert!(!received(address.clone(), hash(&deleted), REFUSED).await);
        assert!(!received(address, hash(&edited), REFUSED).await);
    })
    .await
    .unwrap();

    warnings.sort();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].starts_with("Not shared: Demo/Deleted is not in"));
    assert!(warnings[1].starts_with("Not shared: Demo/Edited is damaged"));
    // Asking for this model alone still fails: there is nothing else to serve.
    let named = ["Demo/Edited".to_string()];
    let asked = client.seed(&named, None, std::future::pending(), |_| {});
    let asked = tokio::time::timeout(Duration::from_secs(SOON), asked).await;
    assert!(asked.unwrap().is_err());

    // Stop also works while the files are read.
    let stop = tokio::task::yield_now;
    client.seed(&named, None, stop(), |_| {}).await.unwrap();
    let (id, none) = (edited.id.share_id(), |_| {});
    let stopped = client.get_until(&id, None, &[], None, stop(), none).await;
    assert!(matches!(stopped, Err(tornad_client::Error::Cancelled)));
}

/// People keep a second copy to try changes. The installed one still goes out.
#[tokio::test]
async fn an_edited_copy_does_not_stop_the_intact_one() {
    let (home, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let origin = Origin::new().await;
    let id = origin.offer("Demo/Twice", "1", &weights(1)).await;
    let installed = origin.get(&client, id, None).await;
    let copy = origin
        .get(&client, id, Some(&folder.path().join("copy")))
        .await;
    origin.node.shutdown().await.unwrap();
    let file = &installed.manifest.files[0];

    replace(&copy.path.join("weights.bin"), &weights(2));
    assert_shared(&client, file).await;

    // The store reads the file of the copy, and only the other folder has the original.
    replace(&installed.path.join("weights.bin"), &weights(1));
    let link = home.path().join("data/node/exports");
    let link = link.join(file.hash.to_string());
    std::fs::write(&link, weights(2)).unwrap();
    assert_shared(&client, file).await;
    assert_eq!(std::fs::read(link).unwrap(), weights(1));
}

/// Publish one model from a folder of this home.
async fn publish(client: &mut Client, folder: &Path, config: &[u8]) {
    let model = folder.join("Model");
    std::fs::create_dir_all(&model).unwrap();
    std::fs::write(model.join("config.json"), config).unwrap();
    if !model.join("weights.gguf").exists() {
        std::fs::write(model.join("weights.gguf"), original()).unwrap();
    }
    let key = client.publisher_key("mine", true).unwrap();
    client
        .publish_directory("mine", &key, folder, Some("MIT"), |_| {})
        .await
        .unwrap();
}
fn original() -> Vec<u8> {
    [b"GGUF".to_vec(), weights(1)].concat()
}
async fn get_mine(client: &Client) -> Installed {
    let got = client.get("mine/Model", None, &[], None, |_| {}).await;
    got.unwrap()
}

#[tokio::test]
async fn a_changed_file_is_not_offered_by_a_publication_either() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let folder = home.path().join("folder");
    publish(&mut client, &folder, b"{\"a\": 1}").await;
    let first = get_mine(&client).await;
    publish(&mut client, &folder, b"{\"a\": 2}").await;
    let shared = &first.manifest.files[1];
    assert_shared(&client, shared).await;

    // Both releases have these weights, which are one file on this disk.
    let installed = first.path.join("weights.gguf");
    std::fs::write(&installed, weights(2)).unwrap();
    let warnings = while_serving(&client, async |address| {
        assert!(!received(address, shared.hash, REFUSED).await);
    });
    let warnings = warnings.await.unwrap();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert_eq!(
        warnings[0],
        "mine/Model: weights.gguf is unavailable, skipping release"
    );
    assert!(warnings[1].starts_with("Not shared: mine/Model is damaged ("));

    std::fs::write(&installed, original()).unwrap();
    assert_shared(&client, shared).await;
    // The publication needs no installed copy.
    std::fs::remove_dir_all(&first.path).unwrap();
    let warnings = while_serving(&client, async |address| {
        assert!(received(address, shared.hash, SOON).await);
    });
    assert_eq!(warnings.await.unwrap().len(), 1);
}

/// Nobody installed this model, so only the date of the file tells that it changed.
#[tokio::test]
async fn a_publication_changed_in_place_must_be_published_again() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let folder = home.path().join("folder");
    publish(&mut client, &folder, b"{}").await;
    // Filesystems count in steps of some milliseconds.
    tokio::time::sleep(Duration::from_millis(50)).await;
    // The store has its own copy of a small file.
    std::fs::write(folder.join("Model/config.json"), b"{\"a\": 1}").unwrap();
    let warnings = while_serving(&client, async |address| {
        assert!(received(address, ContentId::of(b"{}"), SOON).await);
    });
    assert_eq!(warnings.await.unwrap(), [""; 0]);
    let changed = [b"GGUF".to_vec(), weights(2)].concat();
    std::fs::write(folder.join("Model/weights.gguf"), &changed).unwrap();
    let warnings = while_serving(&client, async |address| {
        let published = ContentId::of(&original());
        assert!(!received(address, published, REFUSED).await);
    });
    let expected =
        "mine/Model: a file changed after it was published, skipping release; publish again";
    assert_eq!(warnings.await.unwrap(), [expected]);
    publish(&mut client, &folder, b"{}").await;
    let warnings = while_serving(&client, async |address| {
        assert!(received(address, ContentId::of(&changed), SOON).await);
    });
    assert_eq!(warnings.await.unwrap(), [""; 0]);
}

/// `remove` is part of the advice, and the store can have the only copy of a publication.
#[tokio::test]
async fn removing_a_damaged_release_keeps_what_this_home_publishes() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let folder = home.path().join("folder");
    publish(&mut client, &folder, b"{\"a\": 1}").await;
    let first = get_mine(&client).await;
    std::fs::write(first.path.join("config.json"), b"{\"a\": 3}").unwrap();
    // The publication has its own copy of a small file.
    assert_shared(&client, &first.manifest.files[1]).await;
    publish(&mut client, &folder, b"{\"a\": 2}").await;
    std::fs::remove_dir_all(&folder).unwrap();
    let warnings = while_serving(&client, async |_| {}).await.unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("Not shared: mine/Model is damaged ("));

    client.remove(&first.id.share_id()).await.unwrap();
    assert_shared(&client, &first.manifest.files[1]).await;
    let second = get_mine(&client).await;
    assert_ne!(second.id, first.id);
    client.remove("mine/Model").await.unwrap();
    assert_shared(&client, &first.manifest.files[1]).await;
}

/// Its files stay stored for the publication only if it may offer them.
#[tokio::test]
async fn a_publication_does_not_share_a_private_release() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    publish(&mut client, &home.path().join("folder"), b"{}").await;
    let model = get_mine(&client).await;
    client.set_model_sharing(model.id, false).unwrap();
    let mut ids = vec![model.id];
    ids.extend(model.manifest.files.iter().map(|file| file.hash));
    let refused = async || {
        let run = while_serving(&client, async |address| {
            for id in &ids {
                assert!(!received(address.clone(), *id, REFUSED).await);
            }
        });
        run.await.unwrap()
    };
    assert_eq!(refused().await, [""; 0]);
    client.remove("mine/Model").await.unwrap();
    let warnings = refused().await;
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].ends_with("is unavailable, skipping release"));
}

#[tokio::test]
async fn the_catalog_of_someone_else_keeps_no_files() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(home.path()), true).unwrap();
    let model = install(&client, "Demo/Model", &weights(1)).await;
    let secret = [42; 32];
    client
        .add_source(Source {
            name: "team".into(),
            public_key: ContentId::from_bytes(tornad_core::public_key(&secret)),
            enabled: true,
            priority: 100,
        })
        .unwrap();
    let entry = Entry {
        manifest: model.manifest.clone(),
        metadata: None,
        providers: Vec::new(),
        published: 0,
    };
    let mirror = "https://example.com/catalogs/".to_string();
    client
        .publish_index("team", &secret, &[entry], &[mirror])
        .await
        .unwrap();
    client.remove("Demo/Model").await.unwrap();
    let node = Node::open(&home.path().join("data/node"), true).await;
    let node = node.unwrap();
    assert!(!node.has(model.manifest.files[0].hash).await.unwrap());
    node.shutdown().await.unwrap();
}

/// Publishers take an earlier text back, for example from git.
#[tokio::test]
async fn a_publication_can_go_back_to_an_earlier_file() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let folder = home.path().join("folder");
    let config = folder.join("Model/config.json");
    let [one, two] = [b"{\"a\": 1}", b"{\"a\": 2}"];
    publish(&mut client, &folder, one).await;
    let first = get_mine(&client).await;
    publish(&mut client, &folder, two).await;
    replace(&config, one);
    publish(&mut client, &folder, one).await;
    assert_eq!(get_mine(&client).await.id, first.id);
    assert_shared(&client, &first.manifest.files[0]).await;
}

#[tokio::test]
async fn a_private_model_stays_private_in_a_mirror_report() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let mut lines = String::new();
    let mut models = Vec::new();
    for (name, content) in [("Demo/Private", 1), ("Demo/Public", 2)] {
        let model = install(&client, name, &weights(content)).await;
        let entry = Entry {
            manifest: model.manifest.clone(),
            metadata: None,
            providers: Vec::new(),
            published: 0,
        };
        let line = MirrorLine::Mirrored {
            v: 1,
            id: model.id,
            entry: Box::new(entry),
            refused: Vec::new(),
        };
        lines += &(serde_json::to_string(&line).unwrap() + "\n");
        models.push(model);
    }
    let report = home.path().join("mirror.jsonl");
    std::fs::write(&report, lines).unwrap();
    client.set_model_sharing(models[0].id, false).unwrap();
    // The report alone offers the other one.
    std::fs::remove_dir_all(&models[1].path).unwrap();
    let warnings = while_serving_report(&client, Some(&report), async |address| {
        assert!(received(address.clone(), models[1].id, SOON).await);
        assert!(!received(address.clone(), models[0].id, REFUSED).await);
        assert!(!received(address, models[0].manifest.files[0].hash, REFUSED).await);
    });
    assert_eq!(warnings.await.unwrap(), [""; 0]);
}

#[tokio::test]
async fn an_unplugged_drive_is_not_a_damaged_model() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let (drive, away) = (home.path().join("drive"), home.path().join("away"));
    let origin = Origin::new().await;
    let id = origin.offer("Demo/Model", "1", b"weights").await;
    let copy = origin.get(&client, id, Some(&drive.join("model"))).await;
    std::fs::rename(&drive, &away).unwrap();

    let warnings = while_serving(&client, async |_| {}).await.unwrap();
    let expected = format!(
        "Not shared: Demo/Model is not in {}. Connect its drive",
        copy.path.display()
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with(&expected), "{warnings:?}");

    // A second copy is enough to share the model.
    std::fs::rename(&away, &drive).unwrap();
    origin
        .get(&client, id, Some(&home.path().join("other")))
        .await;
    std::fs::rename(&drive, &away).unwrap();
    let warnings = while_serving(&client, async |address| {
        assert!(received(address, copy.manifest.files[0].hash, SOON).await);
    });
    assert_eq!(warnings.await.unwrap(), [""; 0]);
    origin.node.shutdown().await.unwrap();
}

/// Nothing says that its bytes are wrong, so removing it would lose a good copy.
#[cfg(unix)]
#[tokio::test]
async fn a_model_without_access_is_not_a_damaged_model() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let model = install(&client, "Demo/Closed", b"weights").await;
    let closed = std::fs::Permissions::from_mode(0o000);
    std::fs::set_permissions(model.path.join("weights.bin"), closed).unwrap();

    let warnings = while_serving(&client, async |_| {}).await.unwrap();
    let expected = format!(
        "Not shared: Demo/Closed in {} cannot be read (",
        model.path.display()
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with(&expected), "{warnings:?}");
    assert!(warnings[0].ends_with(')'), "{warnings:?}");
}

/// The system can refuse to delete a file: locked on macOS, in use on Windows.
#[cfg(unix)]
#[tokio::test]
async fn a_link_that_cannot_be_deleted_stops_only_its_model() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let [one, two] = [("Demo/One", 1), ("Demo/Two", 2)];
    let one = install(&client, one.0, &weights(one.1)).await;
    let two = install(&client, two.0, &weights(two.1)).await;
    let (path, file) = (one.path.join("weights.bin"), &one.manifest.files[0]);
    let links = home.path().join("data/node/exports");
    let lock = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&links, mode).unwrap();
    };
    let shared = async || {
        let run = while_serving(&client, async |address: String| {
            assert!(received(address.clone(), two.manifest.files[0].hash, SOON).await);
            assert!(!received(address, file.hash, REFUSED).await);
        });
        run.await.unwrap()
    };

    std::fs::write(&path, weights(3)).unwrap();
    lock(0o555);
    let damaged = shared().await;
    replace(&path, &weights(1));
    let stuck = shared().await;
    let named = ["Demo/One".to_string()];
    let named = client.seed(&named, None, std::future::pending(), |_| {});
    let named = tokio::time::timeout(Duration::from_secs(SOON), named).await;
    let origin = Origin::new().await;
    let next = origin.offer("Demo/One", "2", &weights(1)).await.share_id();
    let from = [origin.node.address().unwrap()];
    let next = client.get(&next, None, &from, None, |_| {}).await;
    origin.node.shutdown().await.unwrap();
    lock(0o755);
    assert_eq!(damaged.len(), 1, "{damaged:?}");
    assert!(damaged[0].starts_with("Not shared: Demo/One is damaged"));
    let expected = format!(
        "Not shared: Demo/One: the store cannot use {} (cannot delete {}: ",
        path.display(),
        links.join(file.hash.to_string()).display()
    );
    assert_eq!(stuck.len(), 1, "{stuck:?}");
    assert!(stuck[0].starts_with(&expected), "{stuck:?}");
    assert!(named.unwrap().is_err());
    let next = next.unwrap_err().to_string();
    assert!(next.starts_with("cannot replace "), "{next}");
    assert_shared(&client, file).await;
}

#[tokio::test]
async fn an_unreadable_saved_catalog_does_not_stop_sharing() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(home.path()), true).unwrap();
    let kept = install(&client, "Demo/Kept", b"kept weights").await;
    let secret = [42; 32];
    client
        .add_source(Source {
            name: "team".into(),
            public_key: ContentId::from_bytes(tornad_core::public_key(&secret)),
            enabled: true,
            priority: 100,
        })
        .unwrap();
    let mirror = "https://example.com/catalogs/".to_string();
    let signed = client
        .publish_index("team", &secret, &[], &[mirror])
        .await
        .unwrap();
    let data = home.path().join("data");
    let snapshot = data.join(format!("catalogs/{}.sqlite", signed.pointer.catalog));
    std::fs::remove_file(snapshot).unwrap();

    let warnings = while_serving(&client, async |address| {
        assert!(received(address, kept.manifest.files[0].hash, SOON).await);
    });
    let warnings = warnings.await.unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let named = warnings[0].contains(&signed.pointer.catalog.to_string());
    assert!(warnings[0].starts_with("team: saved catalog unreadable (") && named);
    assert!(warnings[0].ends_with("; update this source"));
    // What an update does once it has the bytes.
    let update = || client.import_snapshot("team", &signed.packet, &signed.snapshot);
    update().unwrap();

    // An update cannot replace a broken packet, so the advice names the file.
    let key = ContentId::from_bytes(tornad_core::public_key(&secret));
    let packet = data.join("sources").join(format!("{key}.packet"));
    std::fs::write(&packet, b"broken").unwrap();
    let warnings = while_serving(&client, async |_| {}).await.unwrap();
    let advice = format!("; delete {}, then update this source", packet.display());
    assert!(warnings[0].ends_with(&advice), "{warnings:?}");
    assert!(update().is_err());
    std::fs::remove_file(packet).unwrap();
    update().unwrap();
}

#[tokio::test]
async fn an_unreadable_catalog_of_this_home_says_that_its_models_are_not_shared() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let folder = home.path().join("folder");
    publish(&mut client, &folder, b"{}").await;
    let model = get_mine(&client).await;
    let source = client.sources().into_iter().find(|s| s.name == "mine");
    let data = home.path().join("home/data");
    let packet = data.join(format!("sources/{}.packet", source.unwrap().public_key));
    for lost in [data.join("catalogs"), packet.clone()] {
        if lost.is_dir() {
            std::fs::remove_dir_all(lost).unwrap();
        } else {
            std::fs::remove_file(lost).unwrap();
        }
        let warnings = while_serving(&client, async |_| {}).await.unwrap();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].ends_with("what you publish there is not shared; publish again"),
            "{warnings:?}"
        );
        // Nothing says which files to keep, and these can be the last ones.
        let refused = client.remove("mine/Model").await.unwrap_err().to_string();
        let expected = format!("{}, then remove the model. ", warnings[0]);
        assert!(refused.starts_with(&expected), "{refused}");
        assert!(model.path.join("weights.gguf").exists());
        publish(&mut client, &folder, b"{}").await;
    }
    client.remove("mine/Model").await.unwrap();
    assert_shared(&client, &model.manifest.files[1]).await;

    // Without the folder or the key, nobody can publish again.
    install(&client, "Demo/Other", b"weights").await;
    std::fs::remove_file(packet).unwrap();
    let refused = client.remove("Demo/Other").await.unwrap_err().to_string();
    let advice = "If you no longer publish there, run tornad source remove mine first";
    assert!(refused.ends_with(advice), "{refused}");
    client.remove_source("mine").unwrap();
    client.remove("Demo/Other").await.unwrap();
}

/// What getting an installed model again says about it.
async fn advice(client: &Client, id: ContentId, output: Option<&Path>) -> String {
    let id = id.share_id();
    let again = client.get(&id, None, &[], output, |_| {}).await;
    again.unwrap_err().to_string()
}

const DOWNLOAD: &str = "If someone else shares it, you can also remove it and download it again";

#[tokio::test]
async fn following_the_advice_repairs_an_installation() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let origin = Origin::new().await;
    let id = origin.offer("Demo/Model", "1", &weights(1)).await;
    let read = |model: &Installed| std::fs::read(model.path.join("weights.bin")).unwrap();

    let model = origin.get(&client, id, None).await;
    let file = &model.manifest.files[0];
    let away = home.path().join("away");
    std::fs::rename(&model.path, &away).unwrap();
    let missing = format!(
        "Demo/Model is not in {}. Connect its drive or put it back, then restart sharing. {DOWNLOAD}",
        model.path.display()
    );
    assert_eq!(advice(&client, id, None).await, missing);
    std::fs::rename(&away, &model.path).unwrap();
    assert_shared(&client, file).await;
    std::fs::remove_dir_all(&model.path).unwrap();
    assert_eq!(advice(&client, id, None).await, missing);
    client.remove("Demo/Model").await.unwrap();
    let model = origin.get(&client, id, None).await;
    assert_eq!(read(&model), weights(1));

    // The store reads the changed file, so it must notice that the original is another one.
    let path = model.path.join("weights.bin");
    std::fs::write(&path, weights(2)).unwrap();
    let damaged = format!(
        "Demo/Model is damaged (file verification failed: {}). Put the original file back, then restart sharing. {DOWNLOAD}",
        path.display()
    );
    assert_eq!(advice(&client, id, None).await, damaged);
    replace(&path, &weights(1));
    assert_shared(&client, file).await;
    std::fs::write(&path, weights(2)).unwrap();
    assert_eq!(advice(&client, id, None).await, damaged);
    client.remove("Demo/Model").await.unwrap();
    let model = origin.get(&client, id, None).await;
    assert_eq!(read(&model), weights(1));

    // `remove` keeps a folder chosen with -o.
    let folder = home.path().join("chosen");
    let id = origin.offer("Demo/Other", "1", &weights(3)).await;
    let chosen = origin.get(&client, id, Some(&folder)).await;
    std::fs::write(chosen.path.join("weights.bin"), weights(4)).unwrap();
    let chosen = advice(&client, id, Some(&folder)).await;
    let new = format!("{DOWNLOAD} to a new folder");
    assert!(chosen.ends_with(&new), "{chosen}");
    client.remove("Demo/Other").await.unwrap();
    let other = home.path().join("new");
    let chosen = origin.get(&client, id, Some(&other)).await;
    assert_eq!(read(&chosen), weights(3));
    origin.node.shutdown().await.unwrap();
}

/// Nothing may suggest a change in this folder: it has a good model.
#[tokio::test]
async fn a_folder_used_again_for_another_version_is_not_damaged() {
    // Two releases can also have the same label.
    for version in ["2", "1"] {
        let home = tempfile::tempdir().unwrap();
        let client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
        let origin = Origin::new().await;
        let folder = home.path().join("current");
        let one = origin.offer("Demo/Model", "1", &weights(1)).await;
        let two = origin.offer("Demo/Model", version, &weights(2)).await;
        origin.get(&client, one, Some(&folder)).await;
        std::fs::remove_dir_all(&folder).unwrap();
        let current = origin.get(&client, two, Some(&folder)).await;
        origin.node.shutdown().await.unwrap();

        let warnings = while_serving(&client, async |_| {}).await.unwrap();
        let [old, new] = match version {
            "2" => ["Demo/Model@1".into(), "Demo/Model@2".into()],
            _ => [one.share_id(), two.share_id()],
        };
        let expected = format!(
            "Not shared: {old} is no longer in {}: {new} is. Remove {old} if you do not need it",
            folder.display()
        );
        assert_eq!(warnings, [expected]);
        client.remove(&old).await.unwrap();
        assert_shared(&client, &current.manifest.files[0]).await;
        let left = std::fs::read(folder.join("weights.bin")).unwrap();
        assert!(left == weights(2));
    }
}

/// The versions of a model have files in common, and people edit a config in place.
#[tokio::test]
async fn the_next_version_does_not_take_a_changed_file() {
    let longer = [weights(1), weights(2)].concat();
    for (original, changed) in [
        (weights(1), weights(2)),
        (weights(1), longer),
        (b"{\"a\": 1}".to_vec(), b"{\"a\": 2}".to_vec()),
        (b"{\"a\": 1}".to_vec(), b"{\"a\": 10}".to_vec()),
    ] {
        let home = tempfile::tempdir().unwrap();
        let client = Client::open(Paths::at(home.path()), true).unwrap();
        let origin = Origin::new().await;
        let one = origin.offer("Demo/Model", "1", &original).await;
        let two = origin.offer("Demo/Model", "2", &original).await;
        let old = origin.get(&client, one, None).await;
        let old = old.path.join("weights.bin");
        std::fs::write(&old, &changed).unwrap();
        let new = origin.get(&client, two, None).await;
        let new = std::fs::read(new.path.join("weights.bin")).unwrap();
        assert!(new == original);
        assert!(std::fs::read(old).unwrap() == changed);
        origin.node.shutdown().await.unwrap();
    }
}

/// Linux always has another volume, in memory. Elsewhere, name one to run the test.
fn other_volume() -> Option<tempfile::TempDir> {
    let volume = std::env::var_os("TORNAD_TEST_VOLUME").unwrap_or("/dev/shm".into());
    tempfile::tempdir_in(volume).ok()
}

#[tokio::test]
async fn the_store_does_not_depend_on_a_copy_on_another_volume() {
    let Some(drive) = other_volume() else { return };
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let origin = Origin::new().await;
    let id = origin.offer("Demo/Model", "1", &weights(1)).await;
    let installed = origin.get(&client, id, None).await;
    let file = &installed.manifest.files[0];
    let [one, two] = ["one", "two"].map(|name| drive.path().join(name));
    origin.get(&client, id, Some(&one)).await;
    assert_shared(&client, file).await;

    std::fs::write(one.join("weights.bin"), weights(2)).unwrap();
    assert_shared(&client, file).await;
    origin.get(&client, id, Some(&two)).await;
    assert!(std::fs::read(two.join("weights.bin")).unwrap() == weights(1));

    origin.node.shutdown().await.unwrap();
    drop(drive);
    assert_shared(&client, file).await;
}

#[tokio::test]
async fn a_copy_from_another_volume_never_fills_the_disk() {
    let Some(drive) = other_volume() else { return };
    let path = drive.path().join("weights.bin");
    // It takes no room there. Some drives cannot have such a file.
    let file = std::fs::File::create(&path).unwrap();
    if file.set_len(1 << 45).is_err() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let node = Node::open(home.path(), true).await.unwrap();
    let copy = node.retain_file(&path, ContentId::of(b"weights"));
    let copy = tokio::time::timeout(Duration::from_secs(5), copy).await;
    let refused = copy.unwrap().unwrap_err().to_string();
    assert!(refused.starts_with("not enough disk space: it needs "));
    node.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_client_that_stays_open_still_notices_an_edit() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let model = install(&client, "Demo/Model", &weights(1)).await;
    let (path, file) = (model.path.join("weights.bin"), &model.manifest.files[0]);
    assert_shared(&client, file).await;
    std::fs::write(&path, weights(2)).unwrap();
    let warnings = while_serving(&client, async |_| {}).await.unwrap();
    assert!(
        warnings[0].contains("Demo/Model is damaged"),
        "{warnings:?}"
    );
    replace(&path, &weights(1));
    assert_shared(&client, file).await;
    // Nobody shares between this change and its repair. The store still links to the change.
    std::fs::write(&path, weights(2)).unwrap();
    // Windows dates files in steps of 16 ms, and gives the new file the age of the old one.
    tokio::time::sleep(Duration::from_millis(50)).await;
    replace(&path, &weights(1));
    assert_shared(&client, file).await;
}
