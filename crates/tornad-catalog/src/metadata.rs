use crate::{Catalog, Error};
use rusqlite::OptionalExtension;
use tornad_core::{Manifest, ModelMetadata, PublisherInfo, SourceInfo};

fn json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, Error> {
    serde_json::from_str(text)
        .map_err(tornad_core::Error::from)
        .map_err(Error::from)
}
impl Catalog {
    pub(crate) fn has_table(&self, table: &str) -> Result<bool, Error> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
            [table],
            |row| row.get(0),
        )?)
    }
    /// Optional per-version metadata; old snapshots and missing rows remain readable.
    pub fn metadata(&self, id: &str, manifest: &Manifest) -> Result<Option<ModelMetadata>, Error> {
        if !self.has_table("metadata")? {
            return Ok(None);
        }
        let mut stmt = self.0.prepare("SELECT task,tags,parameters,formats,min_memory_bytes,readme_path FROM metadata WHERE version_id=?1")?;
        let mut rows = stmt.query([id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let task: Option<String> = row.get(0)?;
        let value = ModelMetadata {
            // New task vocabulary must not prevent older readers from using a snapshot.
            // The typed writer still only accepts the closed Task enum.
            task: task.and_then(|t| serde_json::from_value(serde_json::Value::String(t)).ok()),
            tags: json(&row.get::<_, String>(1)?)?,
            parameters: count(row.get(2)?)?,
            formats: json(&row.get::<_, String>(3)?)?,
            min_memory_bytes: count(row.get(4)?)?,
            readme_path: row.get(5)?,
        };
        Ok(Some(value.normalized(manifest)?))
    }
    /// Optional publisher presentation, scoped to this source's namespace.
    pub fn publisher_info(&self, namespace: &str) -> Result<Option<PublisherInfo>, Error> {
        if !self.has_table("publisher_info")? {
            return Ok(None);
        }
        let value: Option<(Option<String>, String)> = self
            .0
            .query_row(
                "SELECT display_name,kind FROM publisher_info WHERE namespace=?1",
                [namespace.to_ascii_lowercase()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        value
            .map(|(display_name, kind)| {
                let info = PublisherInfo {
                    display_name,
                    kind: serde_json::from_value(serde_json::Value::String(kind))
                        .map_err(tornad_core::Error::from)?,
                };
                info.validate()?;
                Ok(info)
            })
            .transpose()
    }
    /// Known source keys only. Unknown keys and absent tables are ignored.
    pub fn source_info(&self) -> Result<SourceInfo, Error> {
        if !self.has_table("source_info")? {
            return Ok(SourceInfo::default());
        }
        let mut stmt = self.0.prepare("SELECT key,value FROM source_info WHERE key IN ('name','homepage','ping_url','takedown_url') ORDER BY key")?;
        let pairs = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut object = serde_json::Map::new();
        for pair in pairs {
            let (key, value) = pair?;
            object.insert(key, value.into());
        }
        let info: SourceInfo =
            serde_json::from_value(object.into()).map_err(tornad_core::Error::from)?;
        info.validate()?;
        Ok(info)
    }
    pub(crate) fn validate_info(&self) -> Result<(), Error> {
        self.source_info()?;
        if self.has_table("metadata")? {
            let orphans: bool = self.0.query_row("SELECT EXISTS(SELECT 1 FROM metadata m LEFT JOIN versions v ON v.id=m.version_id WHERE v.id IS NULL)", [], |r| r.get(0))?;
            if orphans {
                return Err(Error::Invalid(
                    "metadata refers to an unknown version".into(),
                ));
            }
        }
        if self.has_table("publisher_info")? {
            let orphans: bool = self.0.query_row("SELECT EXISTS(SELECT 1 FROM publisher_info i LEFT JOIN publishers p ON p.namespace=i.namespace WHERE p.namespace IS NULL)", [], |r| r.get(0))?;
            if orphans {
                return Err(Error::Invalid(
                    "publisher_info refers to an unknown namespace".into(),
                ));
            }
            let mut stmt = self
                .0
                .prepare("SELECT namespace FROM publisher_info ORDER BY namespace")?;
            for ns in stmt.query_map([], |r| r.get::<_, String>(0))? {
                let ns = ns?;
                if ns != ns.to_ascii_lowercase() {
                    return Err(Error::Invalid(
                        "publisher namespace must be lowercase".into(),
                    ));
                }
                self.publisher_info(&ns)?;
            }
        }
        Ok(())
    }
}

fn count(value: Option<i64>) -> Result<Option<u64>, Error> {
    value
        .map(|n| u64::try_from(n).map_err(|_| Error::Invalid("negative metadata count".into())))
        .transpose()
}
