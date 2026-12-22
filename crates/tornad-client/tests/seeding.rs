#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Seed lifecycle and frontend cancellation using real loopback transfers.
use std::future::Future;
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

/// Download a one-file model from a throwaway peer, as a user would.
async fn install(client: &Client, name: &str, bytes: &[u8]) -> Installed {
    let home = tempfile::tempdir().unwrap();
    let origin = Node::open(home.path(), true).await.unwrap();
    let manifest = Manifest {
        v: 1,
        name: name.parse().unwrap(),
        version: "1".into(),
        license: "MIT".into(),
        description: String::new(),
        files: vec![ModelFile {
            path: "weights.bin".into(),
            size: bytes.len() as u64,
            hash: origin.import_bytes(bytes).await.unwrap(),
        }],
        upstream: None,
    };
    let id = origin
        .import_bytes(&manifest.bytes().unwrap())
        .await
        .unwrap();
    let from = [origin.address().unwrap()];
    let entry = client
        .get(&id.share_id(), None, &from, None, |_| {})
        .await
        .unwrap();
    origin.shutdown().await.unwrap();
    entry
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

    let warnings = while_serving(&client, async |address| {
        let other = tempfile::tempdir().unwrap();
        let reader = Node::open(other.path(), true).await.unwrap();
        let hash = |model: &Installed| model.manifest.files[0].hash;
        let from = [address];
        reader.fetch(hash(&kept), &from, 64, |_| {}).await.unwrap();
        for model in [&deleted, &edited] {
            let refused = reader.fetch(hash(model), &from, 64, |_| {});
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), refused).await;
            assert!(!reader.has(hash(model)).await.unwrap());
        }
        reader.shutdown().await.unwrap();
    })
    .await
    .unwrap();

    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("Demo/Deleted"), "{warnings:?}");
    assert!(warnings[0].contains("weights.bin"), "{warnings:?}");
    assert!(warnings[1].contains("Demo/Edited"), "{warnings:?}");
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
    let snapshot = home
        .path()
        .join(format!("data/catalogs/{}.sqlite", signed.pointer.catalog));
    std::fs::remove_file(snapshot).unwrap();

    let warnings = while_serving(&client, async |address| {
        let other = tempfile::tempdir().unwrap();
        let reader = Node::open(other.path(), true).await.unwrap();
        let hash = kept.manifest.files[0].hash;
        reader.fetch(hash, &[address], 64, |_| {}).await.unwrap();
        reader.shutdown().await.unwrap();
    })
    .await
    .unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("team:"), "{warnings:?}");
}

#[tokio::test]
async fn a_damaged_installation_says_how_to_get_it_back() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let model = install(&client, "Demo/Model", b"weights").await;
    std::fs::remove_dir_all(&model.path).unwrap();
    let id = model.id.share_id();
    let again = client.get(&id, None, &[], None, |_| {});
    let reason = again.await.unwrap_err().to_string();
    assert!(reason.starts_with("Demo/Model is damaged"), "{reason}");
    assert!(
        reason.ends_with("Remove it, then download it again"),
        "{reason}"
    );
    // The advice works.
    client.remove("Demo/Model").await.unwrap();
    let model = install(&client, "Demo/Model", b"weights").await;
    assert_eq!(
        std::fs::read(model.path.join("weights.bin")).unwrap(),
        b"weights"
    );
}
