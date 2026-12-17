use crate::{Entry, Error};
use rusqlite::{Connection, params};
use std::{collections::BTreeMap, path::Path};
use tornad_core::{ContentId, PublisherInfo, SourceInfo};

/// Snapshot-level metadata, deliberately separate from immutable manifests.
#[derive(Clone, Debug, Default)]
pub struct SnapshotInfo {
    /// Publisher information keyed by case-folded namespace.
    pub publishers: BTreeMap<String, PublisherInfo>,
    /// Optional source information and service endpoints.
    pub source: SourceInfo,
}
/// Build a snapshot without publisher or source information.
pub fn write_snapshot(path: &Path, entries: &[Entry]) -> Result<ContentId, Error> {
    write_snapshot_with_info(path, entries, &SnapshotInfo::default())
}
/// Build a deterministic schema-1 snapshot; the output must not already exist.
pub fn write_snapshot_with_info(
    path: &Path,
    entries: &[Entry],
    info: &SnapshotInfo,
) -> Result<ContentId, Error> {
    if path.exists() {
        return Err(Error::Invalid(
            "snapshot output already exists; choose a new path".into(),
        ));
    }
    let mut ordered = Vec::new();
    for entry in entries {
        entry.validate()?;
        ordered.push((entry.manifest.id()?, entry));
    }
    ordered.sort_by_key(|(id, _)| *id);
    info.source.validate()?;
    for (namespace, publisher) in &info.publishers {
        publisher.validate()?;
        if !entries
            .iter()
            .any(|e| e.manifest.name.key().split('/').next() == Some(namespace.as_str()))
        {
            return Err(Error::Invalid(
                "publisher namespace must match a model in the snapshot".into(),
            ));
        }
    }
    let mut db = Connection::open(path)?;
    db.execute_batch("PRAGMA user_version=1; PRAGMA journal_mode=DELETE; PRAGMA foreign_keys=ON;
        CREATE TABLE publishers (namespace TEXT PRIMARY KEY);
        CREATE TABLE models (name TEXT PRIMARY KEY, namespace TEXT NOT NULL REFERENCES publishers(namespace));
        CREATE TABLE versions (id TEXT PRIMARY KEY, name TEXT NOT NULL REFERENCES models(name), version TEXT NOT NULL, manifest BLOB NOT NULL, providers TEXT NOT NULL, published INTEGER NOT NULL, UNIQUE(name, version));
        CREATE TABLE files (model_id TEXT NOT NULL REFERENCES versions(id), path TEXT NOT NULL, hash TEXT NOT NULL, size INTEGER NOT NULL, PRIMARY KEY(model_id,path));
        CREATE TABLE metadata (version_id TEXT PRIMARY KEY REFERENCES versions(id), task TEXT, tags TEXT NOT NULL, parameters INTEGER, formats TEXT NOT NULL, min_memory_bytes INTEGER, readme_path TEXT);
        CREATE TABLE publisher_info (namespace TEXT PRIMARY KEY REFERENCES publishers(namespace), display_name TEXT, kind TEXT NOT NULL);
        CREATE TABLE source_info (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE VIRTUAL TABLE search USING fts5(id UNINDEXED, name, description, tags, task);")?;
    let tx = db.transaction()?;
    for (id, entry) in ordered {
        let m = &entry.manifest;
        let id = id.to_string();
        let name = m.name.key();
        let ns = name.split('/').next().unwrap_or_default();
        tx.execute("INSERT OR IGNORE INTO publishers VALUES (?1)", [ns])?;
        tx.execute(
            "INSERT OR IGNORE INTO models VALUES (?1,?2)",
            params![name, ns],
        )?;
        tx.execute(
            "INSERT INTO versions VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                id,
                name,
                m.version,
                m.bytes()?,
                serde_json::to_string(&entry.providers).map_err(tornad_core::Error::from)?,
                entry.published as i64
            ],
        )?;
        let mut files: Vec<_> = m.files.iter().collect();
        files.sort_by_key(|f| &f.path);
        for f in files {
            tx.execute(
                "INSERT INTO files VALUES (?1,?2,?3,?4)",
                params![id, f.path, f.hash.to_string(), f.size as i64],
            )?;
        }
        let metadata = entry
            .metadata
            .as_ref()
            .map(|v| v.normalized(m))
            .transpose()?;
        let (mut tags, mut task) = (String::new(), None);
        if let Some(value) = &metadata {
            tags = value.tags.join(" ");
            task = value.task.map(|t| t.as_str());
            tx.execute(
                "INSERT INTO metadata VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![
                    id,
                    task,
                    serde_json::to_string(&value.tags).map_err(tornad_core::Error::from)?,
                    value.parameters.map(|n| n as i64),
                    serde_json::to_string(&value.formats).map_err(tornad_core::Error::from)?,
                    value.min_memory_bytes.map(|n| n as i64),
                    value.readme_path
                ],
            )?;
        }
        tx.execute(
            "INSERT INTO search VALUES (?1,?2,?3,?4,?5)",
            params![id, name, m.description, tags, task],
        )?;
    }
    for (namespace, value) in &info.publishers {
        let kind = serde_json::to_value(value.kind).map_err(tornad_core::Error::from)?;
        tx.execute(
            "INSERT INTO publisher_info VALUES (?1,?2,?3)",
            params![namespace, value.display_name, kind.as_str()],
        )?;
    }
    for (key, value) in info.source.rows() {
        tx.execute("INSERT INTO source_info VALUES (?1,?2)", [key, value])?;
    }
    tx.commit()?;
    drop(db);
    Ok(ContentId::of(&std::fs::read(path)?))
}
