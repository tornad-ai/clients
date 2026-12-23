#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Seed lifecycle and frontend cancellation using real loopback transfers.
use std::{future::Future, path::Path};
use tornad_client::{Client, ContentId, Event, Installed, Manifest, ModelFile, Paths, Source};
use tornad_net::Node;

#[tokio::test]
async fn installed_models_can_be_reseeded_and_cancelled_cleanly() {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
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
            node.fetch(hash, &[address], content.len() as u64, |_| {})
                .await
                .unwrap();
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
    let node = Node::open(&home.path().join("data/node"), true)
        .await
        .unwrap();
    node.shutdown().await.unwrap();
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
    let _ = tokio::time::timeout(std::time::Duration::from_secs(seconds), asked).await;
    let has = reader.has(id).await.unwrap();
    reader.shutdown().await.unwrap();
    has
}

/// Run `during` with the seeder's address once it serves, then stop it. Returns its warnings.
async fn while_serving<F: Future<Output = ()>>(
    client: &Client,
    during: impl FnOnce(String) -> F,
) -> Result<Vec<String>, tornad_client::Error> {
    let (ready, address) = tokio::sync::oneshot::channel();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let (mut ready, mut warnings) = (Some(ready), Vec::new());
    let log = &mut warnings;
    let serving = client.seed(
        &[],
        None,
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
    let asked = client
        .seed(
            &["Demo/Deleted".into()],
            None,
            std::future::pending(),
            |_| {},
        )
        .await;
    assert!(asked.is_err());
}

/// People keep a second copy to try changes. The installed one still goes out.
#[tokio::test]
async fn an_edited_copy_stops_a_model_only_when_the_store_has_the_same_bytes() {
    let (home, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let origin = Origin::new().await;
    let id = origin.offer("Demo/Twice", "1", b"original weights").await;
    let installed = origin.get(&client, id, None).await;
    let copy = folder.path().join("copy");
    let copied = origin.get(&client, id, Some(&copy)).await;
    origin.node.shutdown().await.unwrap();
    let hash = installed.manifest.files[0].hash;
    let [installed, copied] = [installed, copied].map(|entry| entry.path.join("weights.bin"));
    let replace = |file: &Path, bytes: &[u8]| {
        std::fs::remove_file(file).unwrap();
        std::fs::write(file, bytes).unwrap();
    };

    // Most editors replace the file, so the store keeps its own.
    replace(&copied, b"modified weights");
    let warnings = while_serving(&client, async |address| {
        assert!(received(address, hash, SOON).await);
    });
    assert_eq!(warnings.await.unwrap(), [""; 0]);

    // The installed folder has a file of its own now, and the store's link changed in place:
    // here, or next to the copy when that one is on another volume.
    replace(&installed, b"original weights");
    for links in [
        home.path().join("data/node/exports"),
        folder.path().join(".tornad-blobs"),
    ] {
        std::fs::create_dir_all(&links).unwrap();
        let link = links.join(hash.to_string());
        std::fs::write(&link, b"modified weights").unwrap();
        let warnings = while_serving(&client, async |address| {
            assert!(!received(address, hash, REFUSED).await);
        });
        let warnings = warnings.await.unwrap();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].starts_with("Not shared: Demo/Twice is damaged"));
        std::fs::write(&link, b"original weights").unwrap();
    }
}

/// Publish one model from a folder of this home, then install it here too.
async fn publish(client: &mut Client, folder: &Path) -> Installed {
    std::fs::create_dir_all(folder.join("Model")).unwrap();
    std::fs::write(folder.join("Model/config.json"), b"{\"a\": 1}").unwrap();
    let key = client.publisher_key("mine", true).unwrap();
    client
        .publish_directory("mine", &key, folder, Some("MIT"), |_| {})
        .await
        .unwrap();
    let got = client.get("mine/Model", None, &[], None, |_| {}).await;
    got.unwrap()
}

#[tokio::test]
async fn a_publication_is_offered_unless_its_bytes_changed() {
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let model = publish(&mut client, &home.path().join("folder")).await;
    // The installed copy is the same file as the published one.
    std::fs::write(model.path.join("config.json"), b"{\"a\": 2}").unwrap();
    let warnings = while_serving(&client, async |address| {
        assert!(!received(address, model.id, REFUSED).await);
    });
    let warnings = warnings.await.unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("Not shared: mine/Model is damaged"));

    // Without the installed copy, the publication is all there is, and it is enough.
    std::fs::write(model.path.join("config.json"), b"{\"a\": 1}").unwrap();
    std::fs::remove_dir_all(&model.path).unwrap();
    let warnings = while_serving(&client, async |address| {
        assert!(received(address, model.manifest.files[0].hash, SOON).await);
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
    assert!(warnings[0].starts_with("team: saved catalog unreadable (filesystem error: "));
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
    publish(&mut client, &home.path().join("folder")).await;
    std::fs::remove_dir_all(home.path().join("home/data/catalogs")).unwrap();
    let warnings = while_serving(&client, async |_| {}).await.unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].ends_with("what you publish there is not shared; publish again"),
        "{warnings:?}"
    );
}

/// What getting an installed model again says about it.
async fn advice(client: &Client, id: ContentId, output: Option<&Path>) -> String {
    let id = id.share_id();
    let again = client.get(&id, None, &[], output, |_| {}).await;
    again.unwrap_err().to_string()
}

#[tokio::test]
async fn following_the_advice_repairs_an_installation() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(&home.path().join("home")), true).unwrap();
    let origin = Origin::new().await;
    let id = origin.offer("Demo/Model", "1", b"weights").await;
    let read = |model: &Installed| std::fs::read(model.path.join("weights.bin")).unwrap();

    let model = origin.get(&client, id, None).await;
    std::fs::remove_dir_all(&model.path).unwrap();
    let missing = advice(&client, id, None).await;
    assert!(missing.starts_with("Demo/Model is not in"), "{missing}");
    assert!(missing.ends_with("remove it, then download it again"));
    client.remove("Demo/Model").await.unwrap();
    let model = origin.get(&client, id, None).await;
    assert_eq!(read(&model), b"weights");

    // Another version uses the same file, which `remove` keeps for it.
    let next = origin.offer("Demo/Model", "2", b"weights").await;
    origin.get(&client, next, None).await;
    std::fs::write(model.path.join("weights.bin"), b"EDITED!").unwrap();
    let edited = advice(&client, id, None).await;
    assert!(edited.starts_with("Demo/Model is damaged ("), "{edited}");
    assert!(edited.ends_with("). Remove it, then download it again"));
    client.remove(&id.share_id()).await.unwrap();
    assert_eq!(read(&origin.get(&client, id, None).await), b"weights");
    client.remove(&next.share_id()).await.unwrap();
    assert_eq!(read(&origin.get(&client, next, None).await), b"weights");

    // `remove` keeps a folder chosen with -o.
    let folder = home.path().join("chosen");
    let id = origin.offer("Demo/Other", "1", b"others!").await;
    let model = origin.get(&client, id, Some(&folder)).await;
    std::fs::write(model.path.join("weights.bin"), b"EDITED!").unwrap();
    let chosen = advice(&client, id, Some(&folder)).await;
    let end = format!(
        "Remove it, delete {}, then download it again",
        folder.display()
    );
    assert!(chosen.ends_with(&end), "{chosen}");
    client.remove(&id.share_id()).await.unwrap();
    // On another volume, the folder linked to an anchor that stays next to it.
    let hash = model.manifest.files[0].hash.to_string();
    let anchor = home.path().join(".tornad-blobs").join(hash);
    std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
    std::fs::write(&anchor, b"EDITED!").unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let model = origin.get(&client, id, Some(&folder)).await;
    assert_eq!(read(&model), b"others!");
    assert!(!anchor.exists());
    origin.node.shutdown().await.unwrap();
}
