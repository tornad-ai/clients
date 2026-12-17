use crate::Error;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use tornad_core::{ContentId, Manifest};

pub use tornad_core::CatalogEntry as Entry;

/// Read-only connection to a verified snapshot.
pub struct Catalog(pub(crate) Connection);
impl Catalog {
    /// Open a snapshot without creating files or following SQLite extensions.
    pub fn open(path: &Path) -> Result<Self, Error> {
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
        let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != 1 {
            return Err(Error::Invalid(format!(
                "unsupported schema {version}; update tornad"
            )));
        }
        Ok(Self(db))
    }
    /// Check whether a source defines an immutable identity without loading its manifests.
    pub fn contains(&self, id: ContentId) -> Result<bool, Error> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM versions WHERE id=?1)",
            [id.to_string()],
            |row| row.get(0),
        )?)
    }
    /// Enumerate all versions in stable identity order.
    pub fn entries(&self) -> Result<Vec<Entry>, Error> {
        self.query(
            "SELECT id, manifest, providers, published FROM versions ORDER BY id",
            None,
        )
    }
    /// Search FTS5 with literal words, never interpreting user input as FTS syntax.
    pub fn search(&self, query: &str) -> Result<Vec<Entry>, Error> {
        if query.len() > 1024 {
            return Err(Error::Invalid("search query exceeds 1024 bytes".into()));
        }
        let words = query
            .split_whitespace()
            .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
        if words.is_empty() {
            return self.entries();
        }
        let mut entries = self.query("SELECT v.id, v.manifest, v.providers, v.published FROM versions v JOIN search s ON s.id=v.id WHERE search MATCH ?1 ORDER BY v.id", Some(&words))?;
        entries.sort_by_key(|e| {
            (
                tornad_core::search_rank(&e.manifest.name, query),
                e.manifest.name.key(),
                std::cmp::Reverse(e.published),
            )
        });
        Ok(entries)
    }
    /// Check integrity and every manifest's recorded identity before activation.
    pub fn validate(&self) -> Result<(), Error> {
        let result: String = self.0.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if result != "ok" {
            return Err(Error::Invalid(result));
        }
        self.entries()?;
        self.validate_info()?;
        Ok(())
    }
    fn query(&self, sql: &str, query: Option<&str>) -> Result<Vec<Entry>, Error> {
        let mut stmt = self.0.prepare(sql)?;
        let mut rows = if let Some(q) = query {
            stmt.query([q])?
        } else {
            stmt.query([])?
        };
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            if entries.len() >= 100_000 {
                return Err(Error::Invalid("snapshot exceeds 100000 versions".into()));
            }
            let id: String = row.get(0)?;
            let bytes: Vec<u8> = row.get(1)?;
            let manifest = Manifest::parse(&bytes)?;
            if manifest.id()?.to_string() != id || manifest.bytes()? != bytes {
                return Err(Error::Invalid(
                    "noncanonical manifest or identity mismatch".into(),
                ));
            }
            let providers: String = row.get(2)?;
            let entry = Entry {
                metadata: self.metadata(&id, &manifest)?,
                manifest,
                providers: serde_json::from_str(&providers).map_err(tornad_core::Error::from)?,
                published: u64::try_from(row.get::<_, i64>(3)?)
                    .map_err(|_| Error::Invalid("negative publication order".into()))?,
            };
            entry.validate()?;
            entries.push(entry);
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_snapshot;
    use tornad_core::ModelFile;
    #[test]
    fn snapshot_roundtrip_search_and_tamper_detection() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("catalog.sqlite");
        let m = Manifest {
            v: 1,
            name: "Qwen/Image".parse().unwrap(),
            version: "commit".into(),
            license: "MIT".into(),
            description: "A diffusion model".into(),
            files: vec![ModelFile {
                path: "a.gguf".into(),
                size: 3,
                hash: ContentId::of(b"abc"),
            }],
            upstream: None,
        };
        write_snapshot(
            &path,
            &[Entry {
                metadata: None,
                manifest: m,
                providers: vec![],
                published: 1,
            }],
        )
        .unwrap();
        let catalog = Catalog::open(&path).unwrap();
        catalog.validate().unwrap();
        assert_eq!(catalog.search("diffusion").unwrap().len(), 1);
        assert_eq!(catalog.search("QWEN").unwrap().len(), 1);
        assert!(catalog.search("\" OR absent").unwrap().is_empty());
        drop(catalog);
        Connection::open(&path)
            .unwrap()
            .execute("UPDATE versions SET manifest=CAST('{}' AS BLOB)", [])
            .unwrap();
        assert!(Catalog::open(&path).unwrap().validate().is_err());
    }
}
