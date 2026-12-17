//! Catalog metadata and shared frontend contract verification.
#![allow(clippy::unwrap_used)]
use tornad_catalog::{Catalog, Entry, SnapshotInfo, write_snapshot, write_snapshot_with_info};
use tornad_core::{
    ContentId, Manifest, ModelFile, ModelMetadata, PublisherInfo, PublisherKind, SourceInfo, Task,
};
fn entry() -> Entry {
    Entry {
        manifest: Manifest {
            v: 1,
            name: "Qwen/Model".parse().unwrap(),
            version: "v1".into(),
            license: "MIT".into(),
            description: "Language model".into(),
            files: vec![ModelFile {
                path: "README.md".into(),
                hash: ContentId::of(b"card"),
                size: 4,
            }],
            upstream: None,
        },
        providers: vec![],
        published: 1,
        metadata: Some(ModelMetadata {
            task: Some(Task::TextGeneration),
            tags: vec!["uncensored".into(), "community".into()],
            parameters: Some(9_007_199_254_740_991),
            formats: vec!["mlx".into(), "gguf".into()],
            min_memory_bytes: Some(1),
            readme_path: Some("README.md".into()),
        }),
    }
}
fn info() -> SnapshotInfo {
    SnapshotInfo {
        publishers: [(
            "qwen".into(),
            PublisherInfo {
                display_name: Some("Qwen team".into()),
                kind: PublisherKind::Org,
            },
        )]
        .into(),
        source: SourceInfo {
            name: Some("Community".into()),
            ping_url: Some("https://example.org/ping".into()),
            ..Default::default()
        },
    }
}
#[test]
fn metadata_roundtrip_preserves_identity_and_canonical_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("snapshot.sqlite");
    let original = entry();
    write_snapshot_with_info(&path, std::slice::from_ref(&original), &info()).unwrap();
    let catalog = Catalog::open(&path).unwrap();
    catalog.validate().unwrap();
    let read = catalog.entries().unwrap().remove(0);
    assert_eq!(
        read.manifest.bytes().unwrap(),
        original.manifest.bytes().unwrap()
    );
    assert_eq!(read.manifest.id().unwrap(), original.manifest.id().unwrap());
    assert_eq!(
        read.metadata,
        Some(
            original
                .metadata
                .unwrap()
                .normalized(&read.manifest)
                .unwrap()
        )
    );
    assert_eq!(
        catalog.publisher_info("QWEN").unwrap(),
        info().publishers.get("qwen").cloned()
    );
    assert_eq!(catalog.source_info().unwrap(), info().source);
}
#[test]
fn snapshot_bytes_do_not_depend_on_label_or_entry_order() {
    let temp = tempfile::tempdir().unwrap();
    let a = entry();
    let mut b = a.clone();
    b.manifest.version = "v2".into();
    let first = write_snapshot(&temp.path().join("a.sqlite"), &[a.clone(), b.clone()]).unwrap();
    let mut entries = [b, a];
    for entry in &mut entries {
        let m = entry.metadata.as_mut().unwrap();
        m.tags.reverse();
        m.formats.reverse();
    }
    let second = write_snapshot(&temp.path().join("b.sqlite"), &entries).unwrap();
    assert_eq!(first, second);
}
#[test]
fn fts_matches_tags_and_task_without_query_syntax() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("s.sqlite");
    write_snapshot(&path, &[entry()]).unwrap();
    let catalog = Catalog::open(&path).unwrap();
    for query in ["uncensored", "text-generation", "community uncensored"] {
        assert_eq!(catalog.search(query).unwrap().len(), 1, "{query}");
    }
    assert!(catalog.search("uncensored OR absent").unwrap().is_empty());
}
#[test]
fn older_snapshots_without_additive_tables_remain_readable() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("s.sqlite");
    let mut value = entry();
    value.metadata = None;
    write_snapshot(&path, &[value]).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "DROP TABLE metadata; DROP TABLE publisher_info; DROP TABLE source_info;
         DROP TABLE search; CREATE VIRTUAL TABLE search USING fts5(id, name, description);
         INSERT INTO search SELECT id, name, 'Language model' FROM versions;",
    )
    .unwrap();
    drop(db);
    let catalog = Catalog::open(&path).unwrap();
    catalog.validate().unwrap();
    assert!(catalog.entries().unwrap()[0].metadata.is_none());
    assert_eq!(catalog.source_info().unwrap(), SourceInfo::default());
    assert!(catalog.publisher_info("qwen").unwrap().is_none());
    assert_eq!(catalog.search("qwen").unwrap().len(), 1);
    assert_eq!(catalog.search("language").unwrap().len(), 1);
    assert!(catalog.search("uncensored").unwrap().is_empty());
}
#[test]
fn future_tables_and_source_keys_are_ignored() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("s.sqlite");
    write_snapshot(&path, &[entry()]).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE future (data BLOB); INSERT INTO source_info VALUES ('future', 'not a URL');",
    )
    .unwrap();
    drop(db);
    let catalog = Catalog::open(&path).unwrap();
    catalog.validate().unwrap();
    assert_eq!(catalog.source_info().unwrap(), SourceInfo::default());
}
#[test]
fn invalid_metadata_is_rejected_before_snapshot_activation() {
    for sql in [
        "UPDATE metadata SET parameters=-1",
        "UPDATE metadata SET min_memory_bytes=0",
        "UPDATE metadata SET tags='[\"x\",\"x\"]'",
        "UPDATE metadata SET readme_path='missing.md'",
        "INSERT INTO source_info VALUES ('ping_url','http://example.org')",
        "INSERT INTO publisher_info VALUES ('qwen','Publisher','official')",
        "UPDATE metadata SET version_id='unknown'",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("s.sqlite");
        write_snapshot(&path, &[entry()]).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
        db.execute_batch(sql).unwrap();
        drop(db);
        assert!(Catalog::open(&path).unwrap().validate().is_err(), "{sql}");
    }
}
#[test]
fn missing_metadata_rows_are_valid() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("s.sqlite");
    let mut value = entry();
    value.metadata = None;
    write_snapshot(&path, &[value]).unwrap();
    let catalog = Catalog::open(&path).unwrap();
    catalog.validate().unwrap();
    assert!(catalog.entries().unwrap()[0].metadata.is_none());
}

#[test]
fn unknown_task_is_read_as_none_without_losing_other_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("future.sqlite");
    let original = entry();
    write_snapshot(&path, std::slice::from_ref(&original)).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("UPDATE metadata SET task='embedding'", [])
        .unwrap();
    drop(db);
    let catalog = Catalog::open(&path).unwrap();
    catalog.validate().unwrap();
    let read = catalog.entries().unwrap().remove(0);
    let metadata = read.metadata.unwrap();
    assert_eq!(metadata.task, None);
    assert_eq!(metadata.tags, ["community", "uncensored"]);
    assert_eq!(read.manifest.id().unwrap(), original.manifest.id().unwrap());
    assert_eq!(catalog.search("uncensored").unwrap().len(), 1);
}
#[test]
fn published_requires_exact_json_integers_on_read_and_write() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("safe.sqlite");
    let mut value = entry();
    value.published = 9_007_199_254_740_991;
    write_snapshot(&path, std::slice::from_ref(&value)).unwrap();
    assert_eq!(
        Catalog::open(&path).unwrap().entries().unwrap()[0].published,
        value.published
    );
    value.published += 1;
    assert!(write_snapshot(&temp.path().join("unsafe.sqlite"), &[value]).is_err());
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("UPDATE versions SET published=9007199254740992", [])
        .unwrap();
    drop(db);
    assert!(Catalog::open(&path).unwrap().validate().is_err());
}
