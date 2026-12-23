#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Seed lifecycle and frontend cancellation using real loopback transfers.
use tornad_client::{Client, ContentId, Event, Manifest, ModelFile, Paths};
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
    let node = Node::open(&home.path().join("data/node"), true)
        .await
        .unwrap();
    node.shutdown().await.unwrap();
}
