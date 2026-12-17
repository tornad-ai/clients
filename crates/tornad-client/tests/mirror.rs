#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Mirror a Hugging Face snapshot tree into the store, then resume from the report.
use std::path::Path;
use tornad_client::{Client, Event, MirrorLine, Paths};

fn snapshot(dir: &Path, revision: Option<&str>, files: &[(&str, &[u8])]) {
    for (path, bytes) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    if let Some(revision) = revision {
        let cache = dir.join(".cache/huggingface/download");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(
            cache.join("README.md.metadata"),
            format!("{revision}\netag\n1.0\n"),
        )
        .unwrap();
    }
}
fn lines(report: &Path) -> Vec<MirrorLine> {
    std::fs::read_to_string(report)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[tokio::test]
async fn mirror_keeps_safe_files_reports_the_rest_and_resumes() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join("hf");
    let mut weights = 2u64.to_le_bytes().to_vec();
    weights.extend_from_slice(b"{}");
    snapshot(
        &root.join("Org/Good"),
        Some("abc123"),
        &[
            (
                "README.md",
                b"---\nlicense: mit\npipeline_tag: text-to-image\ntags: [lora]\n---\n# Good\n",
            ),
            ("model.safetensors", &weights),
            ("sam.pt", b"\x80\x02pickle"),
            ("loras.zip", b"PK\x03\x04"),
            ("fake.safetensors", b"\x80\x02}q\x00(X\x05\x00\x00\x00"),
            (".gitattributes", b"*.safetensors lfs"),
        ],
    );
    snapshot(
        &root.join("Org/NoCache"),
        None,
        &[("README.md", b"# none\n")],
    );
    let report = home.path().join("mirror.jsonl");
    let client = Client::open(Paths::at(&home.path().join("tornad")), true).unwrap();

    let summary = client.mirror(&root, &report, |_| {}).await.unwrap();
    assert_eq!(
        (summary.mirrored, summary.skipped, summary.failed),
        (1, 0, 1)
    );
    // Repositories run in sorted order: Org/Good, then Org/NoCache.
    let [
        MirrorLine::Mirrored { entry, refused, .. },
        MirrorLine::Failed { repo, error, .. },
    ] = &lines(&report)[..]
    else {
        panic!("expected one entry then one failure");
    };
    assert_eq!(repo, "Org/NoCache");
    assert!(error.contains("revision unknown"));
    let paths: Vec<_> = entry
        .manifest
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(paths, ["README.md", "model.safetensors"]);
    let refused: Vec<_> = refused
        .iter()
        .map(|r| (r.path.as_str(), r.reason.as_str()))
        .collect();
    assert_eq!(
        refused,
        [
            ("fake.safetensors", "header does not match the format"),
            ("loras.zip", "format not allowed"),
            ("sam.pt", "format not allowed"),
        ]
    );
    assert_eq!(entry.manifest.version, "abc123");
    let MirrorLine::Mirrored { id, .. } = &lines(&report)[0] else {
        unreachable!()
    };
    assert_eq!(*id, entry.manifest.id().unwrap());
    assert_eq!(entry.manifest.license, "mit");
    assert_eq!(entry.manifest.upstream.as_ref().unwrap().repo, "Org/Good");
    let metadata = entry.metadata.as_ref().unwrap();
    assert_eq!(metadata.formats, ["safetensors"]);
    assert_eq!(metadata.readme_path.as_deref(), Some("README.md"));
    #[cfg(unix)]
    {
        // Linked into the store, never copied.
        use std::os::unix::fs::MetadataExt;
        let source = std::fs::metadata(root.join("Org/Good/model.safetensors")).unwrap();
        assert_eq!(source.nlink(), 2);
    }

    let summary = client.mirror(&root, &report, |_| {}).await.unwrap();
    assert_eq!(
        (summary.mirrored, summary.skipped, summary.failed),
        (0, 1, 1)
    );
    assert_eq!(lines(&report).len(), 3);
}

#[tokio::test]
async fn a_seeded_report_serves_mirrored_models_by_id() {
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("hf");
        let mut weights = 2u64.to_le_bytes().to_vec();
        weights.extend_from_slice(b"{}");
        snapshot(
            &root.join("Org/Shared"),
            Some("abc123"),
            &[
                ("README.md", b"---\nlicense: mit\n---\n# Shared\n"),
                ("model.safetensors", &weights),
            ],
        );
        let report = home.path().join("mirror.jsonl");
        let mirror = Client::open(Paths::at(&home.path().join("tornad")), true).unwrap();
        mirror.mirror(&root, &report, |_| {}).await.unwrap();
        let MirrorLine::Mirrored { id, .. } = &lines(&report)[0] else {
            panic!("not mirrored");
        };
        let other = tempfile::tempdir().unwrap();
        let downloader = Client::open(Paths::at(other.path()), true).unwrap();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let mut ready_tx = Some(ready_tx);
        let serving = mirror.seed(
            &[],
            Some(&report),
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
        let fetching = async {
            let address = ready_rx.await.unwrap();
            let installed = downloader
                .get(&id.share_id(), None, &[address], None, |_| {})
                .await
                .unwrap();
            assert_eq!(
                std::fs::read(installed.path.join("model.safetensors")).unwrap(),
                weights
            );
            stop_tx.send(()).unwrap();
        };
        let (result, ()) = tokio::join!(serving, fetching);
        result.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_published_report_resolves_by_name_in_another_home() {
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("hf");
        let weights = b"\x02\0\0\0\0\0\0\0{}".to_vec();
        snapshot(
            &root.join("Org/Named"),
            Some("abc123"),
            &[
                ("README.md", b"---\nlicense: mit\n---\n# Named\n"),
                ("model.safetensors", &weights),
            ],
        );
        let report = home.path().join("mirror.jsonl");
        let mut mirror = Client::open(Paths::at(&home.path().join("tornad")), true).unwrap();
        mirror.mirror(&root, &report, |_| {}).await.unwrap();
        let key_file = home.path().join("source.key");
        let secret = tornad_client::create_source_key(&key_file).unwrap();
        let fixture = tornad_core::FIXTURE_SECRET;
        assert!(
            mirror
                .publish_source("own", &fixture, &report, &[])
                .await
                .is_err()
        );
        let first = mirror
            .publish_source("own", &secret, &report, &[])
            .await
            .unwrap();
        let signed = mirror
            .publish_source("own", &secret, &report, &[])
            .await
            .unwrap();
        assert!(signed.pointer.seq > first.pointer.seq);
        let other_key = [9; 32];
        assert!(
            mirror
                .publish_source("own", &other_key, &report, &[])
                .await
                .is_err()
        );

        let other = tempfile::tempdir().unwrap();
        let mut downloader = Client::open(Paths::at(other.path()), true).unwrap();
        downloader
            .add_source(tornad_client::Source {
                name: "own".into(),
                public_key: tornad_client::ContentId::from_bytes(tornad_client::public_key(
                    &secret,
                )),
                enabled: true,
                priority: 10,
            })
            .unwrap();
        downloader
            .import_snapshot("own", &signed.packet, &signed.snapshot)
            .unwrap();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let mut ready_tx = Some(ready_tx);
        let serving = mirror.seed(
            &[],
            Some(&report),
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
        let fetching = async {
            let address = ready_rx.await.unwrap();
            let installed = downloader
                .get("Org/Named", None, &[address], None, |_| {})
                .await
                .unwrap();
            assert_eq!(
                std::fs::read(installed.path.join("model.safetensors")).unwrap(),
                weights
            );
            stop_tx.send(()).unwrap();
        };
        let (result, ()) = tokio::join!(serving, fetching);
        result.unwrap();
    })
    .await
    .unwrap();
}
