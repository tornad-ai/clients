#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for source trust, resolution, and verified installation.
use std::path::Path;
use tornad_client::{Client, ContentId, Entry, Manifest, ModelFile, Paths, Pointer, Source};
use tornad_net::{Node, encode_packet};

fn manifest(version: &str, bytes: &[u8]) -> Manifest {
    Manifest {
        v: 1,
        name: "Qwen/Model".parse().unwrap(),
        version: version.into(),
        license: "MIT".into(),
        description: "test model".into(),
        files: vec![ModelFile {
            path: "weights/model.gguf".into(),
            size: bytes.len() as u64,
            hash: ContentId::of(bytes),
        }],
        upstream: None,
    }
}
fn source(name: &str, priority: u32, secret: &[u8; 32]) -> Source {
    Source {
        name: name.into(),
        public_key: ContentId::from_bytes(tornad_core::public_key(secret)),
        enabled: true,
        priority,
    }
}
fn snapshot(dir: &Path, entries: &[Entry], seq: u64, secret: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let file = dir.join(format!("{seq}-{}.sqlite", secret[0]));
    let hash = tornad_catalog::write_snapshot(&file, entries).unwrap();
    let pointer = Pointer {
        v: 1,
        seq,
        catalog: hash,
        stats: None,
        providers: vec![ContentId::from_bytes(tornad_core::public_key(secret))],
        mirrors: Vec::new(),
    };
    (
        encode_packet(&pointer, secret).unwrap(),
        std::fs::read(file).unwrap(),
    )
}
#[test]
fn priority_latest_and_signed_atomic_activation_survive_restart() {
    let home = tempfile::tempdir().unwrap();
    let fixtures = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(home.path()), true).unwrap();
    let a = [7; 32];
    let b = [8; 32];
    client.add_source(source("primary", 0, &a)).unwrap();
    client.add_source(source("community", 10, &b)).unwrap();
    let older = Entry {
        metadata: None,
        manifest: manifest("zzz", b"one"),
        providers: vec![],
        published: 1,
    };
    let newer = Entry {
        metadata: None,
        manifest: manifest("aaa", b"two"),
        providers: vec![],
        published: 2,
    };
    let competing = Entry {
        metadata: None,
        manifest: manifest("community", b"three"),
        providers: vec![],
        published: 99,
    };
    let (p1, c1) = snapshot(fixtures.path(), &[older.clone(), newer.clone()], 10, &a);
    let (p2, c2) = snapshot(fixtures.path(), &[competing], 20, &b);
    client.import_snapshot("primary", &p1, &c1).unwrap();
    client.import_snapshot("community", &p2, &c2).unwrap();
    assert_eq!(
        client
            .info("qwen/MODEL", None)
            .unwrap()
            .entry
            .manifest
            .version,
        "aaa"
    );
    assert_eq!(
        client.info("qwen/model@zzz", None).unwrap().id,
        older.manifest.id().unwrap()
    );
    assert_eq!(
        client
            .info("qwen/model", Some("community"))
            .unwrap()
            .entry
            .manifest
            .version,
        "community"
    );
    assert!(client.info("qwen/model@community", None).is_err());
    assert_eq!(client.search("model", None).unwrap().len(), 1);
    assert!(client.import_snapshot("primary", &p2, &c2).is_err());
    let (bad_packet, _) = snapshot(fixtures.path(), std::slice::from_ref(&older), 11, &a);
    assert!(
        client
            .import_snapshot("primary", &bad_packet, b"not sqlite")
            .is_err()
    );
    let (rollback, rollback_db) = snapshot(fixtures.path(), &[older], 9, &a);
    assert!(
        client
            .import_snapshot("primary", &rollback, &rollback_db)
            .is_err()
    );
    assert!(Client::open(Paths::at(home.path()), true).is_err());
    drop(client);
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    assert_eq!(
        client.info("qwen/model", None).unwrap().id,
        newer.manifest.id().unwrap()
    );
    assert!(
        client
            .import_snapshot("primary", &rollback, &rollback_db)
            .is_err()
    );
}
#[tokio::test]
async fn hash_only_download_reuses_cache_and_preserves_custom_outputs() {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let seed_home = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let seed = Node::open(seed_home.path(), true).await.unwrap();
        let bytes = vec![9; 512 * 1024];
        let m = manifest("a1b2c3d", &bytes);
        seed.import_bytes(&bytes).await.unwrap();
        let id = seed.import_bytes(&m.bytes().unwrap()).await.unwrap();
        let client = Client::open(Paths::at(home.path()), true).unwrap();
        let entry = client
            .get(
                &id.share_id(),
                None,
                &[seed.address().unwrap()],
                None,
                |_| {},
            )
            .await
            .unwrap();
        assert_eq!(
            std::fs::read(entry.path.join("weights/model.gguf")).unwrap(),
            bytes
        );
        assert_eq!(client.list().unwrap().len(), 1);
        seed.shutdown().await.unwrap();
        // No providers: both manifest and weights must now come from the persistent cache.
        let custom = home.path().join("custom-output");
        client
            .get(&id.share_id(), None, &[], Some(&custom), |_| {})
            .await
            .unwrap();
        let removed = client.remove(&id.share_id()).await.unwrap();
        assert_eq!(removed.models.len(), 2);
        assert!(!entry.path.exists());
        assert!(custom.exists());
        assert!(client.list().unwrap().is_empty());
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn bad_size_does_not_publish_a_partial_installation() {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let seed_home = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let seed = Node::open(seed_home.path(), true).await.unwrap();
        seed.import_bytes(b"actual bytes").await.unwrap();
        let mut m = manifest("bad-size", b"actual bytes");
        m.files[0].size = 1;
        let id = seed.import_bytes(&m.bytes().unwrap()).await.unwrap();
        let client = Client::open(Paths::at(home.path()), true).unwrap();
        let target = home.path().join("output");
        assert!(
            client
                .get(
                    &id.share_id(),
                    None,
                    &[seed.address().unwrap()],
                    Some(&target),
                    |_| {}
                )
                .await
                .is_err()
        );
        assert!(!target.exists());
        assert!(client.list().unwrap().is_empty());
        seed.shutdown().await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn multi_file_transfers_are_bounded_and_events_remain_ordered_per_file() {
    use std::collections::{BTreeMap, BTreeSet};
    use tornad_client::Event;
    tokio::time::timeout(std::time::Duration::from_secs(45), async {
        let seed_home = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let seed = Node::open(seed_home.path(), true).await.unwrap();
        let mut m = manifest("sharded", b"");
        m.files.clear();
        for n in 0..9 {
            let bytes = vec![n; 1024 * 1024];
            let hash = seed.import_bytes(&bytes).await.unwrap();
            m.files.push(ModelFile {
                path: format!("transformer/model-{n:05}.safetensors"),
                size: bytes.len() as u64,
                hash,
            });
        }
        let id = seed.import_bytes(&m.bytes().unwrap()).await.unwrap();
        let client = Client::open(Paths::at(home.path()), true).unwrap();
        let mut active = BTreeSet::new();
        let mut finished = BTreeSet::new();
        let mut counts = BTreeMap::new();
        let mut maximum = 0;
        let entry = client
            .get(
                &id.share_id(),
                None,
                &[seed.address().unwrap()],
                None,
                |event| match event {
                    Event::Started { name, .. } if name != "manifest" => {
                        assert!(!finished.contains(&name));
                        assert!(active.insert(name));
                        maximum = maximum.max(active.len());
                        assert!(active.len() <= 4);
                    }
                    Event::Progress { name, bytes } if name != "manifest" => {
                        assert!(active.contains(&name));
                        let previous = counts.entry(name).or_insert(0);
                        assert!(bytes >= *previous);
                        *previous = bytes;
                    }
                    Event::Cached { name } if name != "manifest" => {
                        assert!(active.contains(&name));
                    }
                    Event::Finished { name } if name != "manifest" => {
                        assert!(active.remove(&name));
                        assert!(finished.insert(name));
                    }
                    _ => {}
                },
            )
            .await
            .unwrap();
        assert_eq!(maximum, 4, "fixture must actually overlap four transfers");
        assert!(active.is_empty());
        assert_eq!(finished.len(), 9);
        assert!(entry.path.ends_with("models/qwen/model/sharded"));
        for file in m.files {
            assert_eq!(
                ContentId::of(&std::fs::read(entry.path.join(file.path)).unwrap()),
                file.hash
            );
        }
        seed.shutdown().await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn readable_layout_disambiguates_same_labels_and_sanitizes_versions() {
    let seed_home = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let seed = Node::open(seed_home.path(), true).await.unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let mut entries = Vec::new();
    for (version, bytes) in [
        ("v1", b"one".as_slice()),
        ("v1", b"two"),
        ("V1", b"three"),
        ("refs/../main", b"four"),
    ] {
        let m = manifest(version, bytes);
        seed.import_bytes(bytes).await.unwrap();
        let id = seed.import_bytes(&m.bytes().unwrap()).await.unwrap();
        entries.push(
            client
                .get(
                    &id.share_id(),
                    None,
                    &[seed.address().unwrap()],
                    None,
                    |_| {},
                )
                .await
                .unwrap(),
        );
    }
    assert!(entries[0].path.ends_with("qwen/model/v1"));
    assert!(
        entries[1]
            .path
            .ends_with(format!("qwen/model/v1--{}", entries[1].id))
    );
    assert!(
        entries[2]
            .path
            .ends_with(format!("qwen/model/V1--{}", entries[2].id))
    );
    assert!(entries[3].path.ends_with("qwen/model/refs%2F..%2Fmain"));
    for entry in entries {
        client.remove(&entry.id.share_id()).await.unwrap();
        assert!(!entry.path.exists());
    }
    seed.shutdown().await.unwrap();
}

#[tokio::test]
async fn reused_installation_detects_same_size_local_modification() {
    let seed_home = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let seed = Node::open(seed_home.path(), true).await.unwrap();
    let bytes = b"original weights";
    let m = manifest("v1", bytes);
    seed.import_bytes(bytes).await.unwrap();
    let id = seed.import_bytes(&m.bytes().unwrap()).await.unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let entry = client
        .get(
            &id.share_id(),
            None,
            &[seed.address().unwrap()],
            None,
            |_| {},
        )
        .await
        .unwrap();
    std::fs::write(entry.path.join("weights/model.gguf"), vec![0; bytes.len()]).unwrap();
    let error = client
        .get(&id.share_id(), None, &[], None, |_| {})
        .await
        .unwrap_err();
    assert!(error.to_string().contains("verification failed"));
    seed.shutdown().await.unwrap();
}

#[test]
fn metadata_reaches_search_detail_and_source_json() {
    use tornad_core::{ModelMetadata, PublisherInfo, PublisherKind, SourceInfo, Task};
    let home = tempfile::tempdir().unwrap();
    let fixtures = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(home.path()), true).unwrap();
    let secret = [19; 32];
    client.add_source(source("primary", 0, &secret)).unwrap();
    assert!(client.source_views().unwrap()[0].sequence.is_none());
    let entry = Entry {
        manifest: manifest("v1", b"weights"),
        providers: vec![],
        published: 1,
        metadata: Some(ModelMetadata {
            task: Some(Task::TextGeneration),
            tags: vec!["uncensored".into()],
            ..Default::default()
        }),
    };
    let info = tornad_catalog::SnapshotInfo {
        publishers: [(
            "qwen".into(),
            PublisherInfo {
                display_name: Some("Qwen team".into()),
                kind: PublisherKind::Org,
            },
        )]
        .into(),
        source: SourceInfo {
            name: Some("Primary catalog".into()),
            ..Default::default()
        },
    };
    let path = fixtures.path().join("metadata.sqlite");
    let hash = tornad_catalog::write_snapshot_with_info(&path, std::slice::from_ref(&entry), &info)
        .unwrap();
    let pointer = Pointer {
        v: 1,
        seq: 1,
        catalog: hash,
        stats: None,
        providers: vec![ContentId::from_bytes(tornad_core::public_key(&secret))],
        mirrors: Vec::new(),
    };
    client
        .import_snapshot(
            "primary",
            &encode_packet(&pointer, &secret).unwrap(),
            &std::fs::read(path).unwrap(),
        )
        .unwrap();
    let hit = client.search("uncensored", None).unwrap().remove(0);
    let detail = client.info("qwen/model", None).unwrap();
    assert_eq!(
        serde_json::to_value(&hit).unwrap(),
        serde_json::to_value(&detail).unwrap()
    );
    assert_eq!(hit.id, entry.manifest.id().unwrap());
    assert_eq!(
        hit.publisher.unwrap().display_name.as_deref(),
        Some("Qwen team")
    );
    let sources = serde_json::to_value(client.source_views().unwrap()).unwrap();
    assert_eq!(sources[0]["name"], "primary");
    assert_eq!(sources[0]["info"]["name"], "Primary catalog");
    assert_eq!(sources[0]["sequence"], 1);
}

#[test]
fn local_source_alias_does_not_claim_an_unrelated_installation() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::at(home.path());
    let mut client = Client::open(paths.clone(), true).unwrap();
    client.add_source(source("local", 0, &[20; 32])).unwrap();
    let manifest = manifest("installed-only", b"local");
    let installation = tornad_client::Installed {
        id: manifest.id().unwrap(),
        manifest,
        path: home.path().join("model"),
        managed: true,
        shared: None,
        files: None,
    };
    std::fs::write(
        paths.data.join("installed.json"),
        serde_json::to_vec(&vec![installation]).unwrap(),
    )
    .unwrap();
    let detail = client.info("Qwen/Model", None).unwrap();
    assert_eq!(detail.source, "local");
    assert!(detail.publisher.is_none());
    assert_eq!(detail.source_info, tornad_core::SourceInfo::default());
}

/// Whether the home's store still holds a blob, opened only after the client is done with it.
async fn stored(home: &Path, id: ContentId) -> bool {
    let node = Node::open(&home.join("data/node"), true).await.unwrap();
    let has = node.has(id).await.unwrap();
    node.shutdown().await.unwrap();
    has
}

#[tokio::test]
async fn remove_frees_stored_files_that_no_other_installation_uses() {
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        let seed_home = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let seed = Node::open(seed_home.path(), true).await.unwrap();
        let shared = vec![3; 256 * 1024];
        let own = vec![4; 256 * 1024];
        let one = manifest("v1", &shared);
        let mut two = manifest("v2", &shared);
        two.files.push(ModelFile {
            path: "extra.bin".into(),
            size: own.len() as u64,
            hash: ContentId::of(&own),
        });
        seed.import_bytes(&shared).await.unwrap();
        seed.import_bytes(&own).await.unwrap();
        let one_id = seed.import_bytes(&one.bytes().unwrap()).await.unwrap();
        let two_id = seed.import_bytes(&two.bytes().unwrap()).await.unwrap();
        let client = Client::open(Paths::at(home.path()), true).unwrap();
        let from = [seed.address().unwrap()];
        let kept = client
            .get(&one_id.share_id(), None, &from, None, |_| {})
            .await
            .unwrap();
        client
            .get(&two_id.share_id(), None, &from, None, |_| {})
            .await
            .unwrap();
        seed.shutdown().await.unwrap();
        let removed = client.remove(&two_id.share_id()).await.unwrap();
        assert_eq!(removed.models.len(), 1);
        let anchors = home.path().join("data/node/exports");
        assert!(!anchors.join(ContentId::of(&own).to_string()).exists());
        assert!(anchors.join(ContentId::of(&shared).to_string()).exists());
        assert!(!stored(home.path(), ContentId::of(&own)).await);
        assert!(!stored(home.path(), two_id).await);
        assert!(stored(home.path(), ContentId::of(&shared)).await);
        // The other version still installs from the store alone and verifies.
        let again = client
            .get(&one_id.share_id(), None, &[], None, |_| {})
            .await
            .unwrap();
        assert_eq!(again.path, kept.path);
        client.remove(&one_id.share_id()).await.unwrap();
        assert!(
            !home.path().join("data/models/qwen").exists(),
            "empty parents go too"
        );
        assert!(!stored(home.path(), ContentId::of(&shared)).await);
        assert!(!anchors.join(ContentId::of(&shared).to_string()).exists());
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_stopped_download_resumes_or_is_cleared_by_remove() {
    use tornad_client::{Error, Event};
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        let seed_home = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let seed = Node::open(seed_home.path(), true).await.unwrap();
        let first = vec![5; 128 * 1024];
        let mut m = manifest("v1", &first);
        let mut contents = vec![first];
        for n in 0..8u8 {
            let bytes = vec![n; 8 * 1024 * 1024];
            m.files.push(ModelFile {
                path: format!("shard-{n}.bin"),
                size: bytes.len() as u64,
                hash: ContentId::of(&bytes),
            });
            contents.push(bytes);
        }
        for bytes in &contents {
            seed.import_bytes(bytes).await.unwrap();
        }
        let id = seed.import_bytes(&m.bytes().unwrap()).await.unwrap();
        let client = Client::open(Paths::at(home.path()), true).unwrap();
        let from = [seed.address().unwrap()];
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let mut stop = Some(stop);
        let error = client
            .get_until(
                &id.share_id(),
                None,
                &from,
                None,
                async {
                    let _ = stopped.await;
                },
                |event| {
                    // The manifest reports progress too; stop once a model file is moving.
                    if let Event::Progress { name, .. } = &event
                        && name != "manifest"
                        && let Some(stop) = stop.take()
                    {
                        let _ = stop.send(());
                    }
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Cancelled), "{error}");
        assert!(client.list().unwrap().is_empty());
        assert!(!home.path().join("data/models/qwen").exists());
        // The manifest is kept, so a hash-only remove knows which files to clear.
        assert!(stored(home.path(), id).await);
        let removed = client.remove(&id.share_id()).await.unwrap();
        assert!(removed.models.is_empty());
        assert!(!stored(home.path(), id).await);
        for file in &m.files {
            assert!(!stored(home.path(), file.hash).await, "{}", file.path);
        }
        assert!(client.remove(&id.share_id()).await.is_err());
        // Nothing is left to resume from, and a fresh download still completes.
        let entry = client
            .get(&id.share_id(), None, &from, None, |_| {})
            .await
            .unwrap();
        assert_eq!(client.list().unwrap().len(), 1);
        assert!(entry.path.join("shard-7.bin").exists());
        seed.shutdown().await.unwrap();
    })
    .await
    .unwrap();
}

#[cfg(unix)]
#[test]
fn a_busy_home_names_the_process_holding_it() {
    let home = tempfile::tempdir().unwrap();
    let studio = Client::open_as(Paths::at(home.path()), true, "tornad studio").unwrap();
    let Err(error) = Client::open(Paths::at(home.path()), true) else {
        panic!("the home should be locked");
    };
    assert!(
        error.to_string().contains("in use by tornad studio"),
        "{error}"
    );
    drop(studio);
    Client::open(Paths::at(home.path()), true).unwrap();
}

#[test]
fn a_new_home_trusts_the_official_source_and_never_the_fixture_key() {
    let home = tempfile::tempdir().unwrap();
    let client = Client::open(Paths::at(home.path()), true).unwrap();
    let sources = client.sources();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].name, tornad_client::OFFICIAL_SOURCE);
    assert_eq!(
        sources[0].public_key.to_string(),
        tornad_client::OFFICIAL_SOURCE_KEY
    );
    assert_ne!(
        sources[0].public_key,
        ContentId::from_bytes(tornad_core::public_key(&tornad_core::FIXTURE_SECRET))
    );
}

#[tokio::test]
async fn an_index_publishes_a_catalog_served_over_https_without_a_node() {
    let indexer = tempfile::tempdir().unwrap();
    let reader = tempfile::tempdir().unwrap();
    let secret = [42; 32];
    let m = manifest("v1", b"weights");
    let entry = Entry {
        manifest: m.clone(),
        providers: vec![ContentId::of(b"nas")],
        metadata: None,
        published: 1,
    };
    let mirror = "https://tornad.ai/v1/catalogs/".to_string();
    let mut client = Client::open(Paths::at(indexer.path()), true).unwrap();
    let signed = client
        .publish_index("index", &secret, &[entry], std::slice::from_ref(&mirror))
        .await
        .unwrap();
    assert!(signed.pointer.providers.is_empty());
    assert_eq!(signed.pointer.mirrors, vec![mirror]);
    assert!(
        !indexer.path().join("data/node").exists(),
        "no peer-to-peer node"
    );
    let saved = indexer
        .path()
        .join(format!("data/catalogs/{}.sqlite", signed.pointer.catalog));
    assert_eq!(std::fs::read(saved).unwrap(), signed.snapshot);
    let mut reader = Client::open(Paths::at(reader.path()), true).unwrap();
    reader.add_source(source("index", 100, &secret)).unwrap();
    reader
        .import_snapshot("index", &signed.packet, &signed.snapshot)
        .unwrap();
    assert_eq!(reader.info("qwen/model", None).unwrap().id, m.id().unwrap());
    let next = client.publish_index("index", &secret, &[], &[]).await;
    assert!(
        next.is_err(),
        "a pointer with no way to fetch it is refused"
    );
}

#[tokio::test]
async fn team_directory_is_independent_signed_and_retrievable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("models");
    let model = root.join("Tiny");
    std::fs::create_dir_all(&model).unwrap();
    let key = dir.path().join("team.key");
    let secret = tornad_client::create_source_key(&key).unwrap();
    let bytes = b"GGUFtest-model";
    std::fs::write(model.join("weights.gguf"), bytes).unwrap();
    std::fs::write(model.join("unsafe.py"), b"ignore").unwrap();
    std::fs::write(model.join("README.md"), b"---\nlicense: mit\n---\nTiny").unwrap();
    let mut team = Client::open(Paths::at(&dir.path().join("team")), true).unwrap();
    let mut reader = Client::open(Paths::at(&dir.path().join("reader")), true).unwrap();
    team.remove_source("tornad").unwrap();
    reader.remove_source("tornad").unwrap();
    let mut skipped = false;
    let signed = team
        .publish_directory("studio", &key, &root, None, |e| {
            if matches!(e, tornad_client::Event::Warning { .. }) {
                skipped = true
            }
        })
        .await
        .unwrap();
    assert!(skipped);
    reader.add_source(source("friends", 100, &secret)).unwrap();
    reader
        .import_snapshot("friends", &signed.packet, &signed.snapshot)
        .unwrap();
    let info = reader.info("studio/Tiny", Some("friends")).unwrap();
    assert_eq!(info.entry.manifest.license, "mit");
    assert_eq!(info.entry.manifest.files.len(), 2);
    assert!(info.entry.manifest.upstream.is_none());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (stop, done) = tokio::sync::oneshot::channel();
    let mut tx = Some(tx);
    let serve = team.seed(&[], None, async { done.await.unwrap() }, |e| {
        if let tornad_client::Event::Serving { address, .. } = e
            && let Some(tx) = tx.take()
        {
            tx.send(address).unwrap();
        }
    });
    let download = async {
        let addr = rx.await.unwrap();
        let install = reader
            .get("studio/Tiny", Some("friends"), &[addr], None, |_| {})
            .await
            .unwrap();
        assert_eq!(
            std::fs::read(install.path.join("weights.gguf")).unwrap(),
            bytes
        );
        stop.send(()).unwrap();
    };
    let (served, ()) = tokio::join!(serve, download);
    served.unwrap();
    // Updating the directory advances the signed sequence. Replacing the signer is refused.
    let other = dir.path().join("other.key");
    tornad_client::create_source_key(&other).unwrap();
    assert!(
        team.publish_directory("studio", &other, &root, None, |_| {})
            .await
            .is_err()
    );
    let again = team
        .publish_directory("studio", &key, &root, None, |_| {})
        .await
        .unwrap();
    assert!(again.pointer.seq > signed.pointer.seq);
}

#[tokio::test]
async fn team_publisher_rejects_accidental_secrets_or_missing_licenses() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = Client::open(Paths::at(&dir.path().join("team")), true).unwrap();
    let root = dir.path().join("models");
    let model = root.join("Tiny");
    std::fs::create_dir_all(&model).unwrap();
    let key = dir.path().join("signing.key");
    let secret = tornad_client::create_source_key(&key).unwrap();
    std::fs::write(model.join("README.md"), "notes").unwrap();
    assert!(
        client
            .publish_directory("test", &key, &root, None, |_| {})
            .await
            .is_err()
    );
    let copy = model.join("keys.txt");
    std::fs::write(&copy, secret).unwrap();
    for file in [&key, &copy] {
        assert!(
            client
                .publish_directory("test", file, &root, Some("MIT"), |_| {})
                .await
                .is_err()
        );
    }
    assert!(client.sources().iter().all(|s| s.name != "test"));
}

#[tokio::test]
async fn managed_publisher_links_survive_restart_and_missing_keys_never_rotate() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("publisher");
    let mut client = Client::open(Paths::at(&home), true).unwrap();
    let root = tmp.path().join("models");
    let model = root.join("tiny");
    std::fs::create_dir_all(&model).unwrap();
    std::fs::write(model.join("config.json"), b"{}").unwrap();
    let key = client.publisher_key("studio", true).unwrap();
    assert!(client.publisher_key("tornad", true).is_err());
    client
        .publish_directory("studio", &key, &root, Some("mit"), |_| {})
        .await
        .unwrap();
    let invite = client.invitation("studio").unwrap();
    let link = invite.preview.as_ref().unwrap();
    assert!(link.len() < 2048);
    assert_eq!(tornad_client::parse_invite(link).unwrap().key, invite.key);
    let other = tmp.path().join("other.key");
    tornad_client::create_source_key(&other).unwrap();
    assert!(
        client
            .submit_release("studio", "studio/tiny", &other)
            .await
            .unwrap_err()
            .to_string()
            .contains("signing key")
    );
    drop(client);
    let reopened = Client::open(Paths::at(&home), true).unwrap();
    assert_eq!(reopened.invitation("studio").unwrap(), invite);
    std::fs::remove_file(&key).unwrap();
    assert!(reopened.publisher_key("studio", true).is_err());
    assert!(!key.exists());
}
