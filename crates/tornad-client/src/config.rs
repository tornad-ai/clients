use crate::{Error, Source};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    path::{Path, PathBuf},
};
use tornad_catalog::atomic_write;

/// Platform-specific storage locations, or an isolated --home for tests and peers.
#[derive(Clone, Debug)]
pub struct Paths {
    /// Sources and other user preferences.
    pub config: PathBuf,
    /// Durable catalogs, keys, blobs and managed models.
    pub data: PathBuf,
}
impl Paths {
    /// Resolve standard macOS, Linux, or Windows application directories.
    pub fn platform() -> Result<Self, Error> {
        let dirs = directories::ProjectDirs::from("ai", "tornad", "tornad").ok_or_else(|| {
            Error::Invalid("cannot determine application directories; pass --home".into())
        })?;
        Ok(Self {
            config: dirs.config_dir().into(),
            data: dirs.data_dir().into(),
        })
    }
    /// Isolate a node beneath an explicit directory.
    pub fn at(root: &Path) -> Self {
        Self {
            config: root.join("config"),
            data: root.join("data"),
        }
    }
    pub(crate) fn snapshots(&self) -> PathBuf {
        self.data.join("catalogs")
    }
    pub(crate) fn packet(&self, source: &Source) -> PathBuf {
        self.data
            .join("sources")
            .join(format!("{}.packet", source.public_key))
    }
    pub(crate) fn node(&self) -> PathBuf {
        self.data.join("node")
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    pub sources: Vec<Source>,
}

/// Serializes local state mutations across processes. Drop releases the lock.
pub struct Client {
    pub(crate) paths: Paths,
    pub(crate) config: Config,
    pub(crate) local_only: bool,
    pub(crate) browser_stats: Option<tokio::sync::mpsc::Sender<crate::BrowserStats>>,
    _lock: File,
}
/// Alias of the catalog tornad.ai signs, trusted by every new home.
pub const OFFICIAL_SOURCE: &str = "tornad";
/// Public key of that catalog. The secret stays offline, with a copy on the indexer.
pub const OFFICIAL_SOURCE_KEY: &str =
    "3e42d498a520e0ab649e6735a54ab0f6dac09309bb40a3d050b3bd35feb9f74e";
/// The official source as a new home trusts it; users can disable or remove it.
pub fn official_source() -> Result<Source, Error> {
    Ok(Source {
        name: OFFICIAL_SOURCE.into(),
        public_key: OFFICIAL_SOURCE_KEY.parse()?,
        enabled: true,
        priority: 0,
    })
}
impl Client {
    /// Open a client without starting any network services.
    pub fn open(paths: Paths, local_only: bool) -> Result<Self, Error> {
        Self::open_as(paths, local_only, "")
    }
    /// Open a client and record `owner` in the lock, so another process that finds the home in
    /// use can name it, for example "tornad studio".
    pub fn open_as(paths: Paths, local_only: bool, owner: &str) -> Result<Self, Error> {
        std::fs::create_dir_all(&paths.data)?;
        let mut lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(paths.data.join("client.lock"))?;
        if lock.try_lock().is_err() {
            // Windows locks the bytes too, so the read fails there and the message stays generic.
            let holder =
                std::fs::read_to_string(paths.data.join("client.lock")).unwrap_or_default();
            return Err(Error::Invalid(match holder.trim() {
                "" => "this tornad home is in use; stop the other command or choose another --home"
                    .into(),
                holder => format!(
                    "this tornad home is in use by {holder}; quit it or choose another --home"
                ),
            }));
        }
        lock.set_len(0)?;
        std::io::Write::write_all(&mut lock, owner.as_bytes())?;
        let config_path = paths.config.join("sources.json");
        let config: Config = match std::fs::read(&config_path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config {
                sources: vec![official_source()?],
            },
            Err(e) => return Err(e.into()),
        };
        let mut aliases = std::collections::BTreeSet::new();
        for source in &config.sources {
            source.validate()?;
            if !aliases.insert(&source.name) {
                return Err(Error::Invalid(
                    "duplicate source alias in configuration".into(),
                ));
            }
        }
        Ok(Self {
            paths,
            config,
            local_only,
            browser_stats: None,
            _lock: lock,
        })
    }
    /// List configured sources in resolution order.
    pub fn sources(&self) -> Vec<Source> {
        let mut sources = self.config.sources.clone();
        sources.sort_by(|a, b| (a.priority, &a.name).cmp(&(b.priority, &b.name)));
        sources
    }
    /// Add a source, explicitly trusting the supplied public key.
    pub fn add_source(&mut self, source: Source) -> Result<(), Error> {
        source.validate()?;
        if self.config.sources.iter().any(|s| s.name == source.name) {
            return Err(Error::Invalid(
                "source alias already exists; remove it before changing its key".into(),
            ));
        }
        let mut sources = self.config.sources.clone();
        sources.push(source);
        self.save_sources(sources)
    }
    /// Remove a source alias. Cached sequence history is retained by public key.
    pub fn remove_source(&mut self, name: &str) -> Result<(), Error> {
        self.source(name)?;
        let sources = self
            .config
            .sources
            .iter()
            .filter(|s| s.name != name)
            .cloned()
            .collect();
        self.save_sources(sources)
    }
    /// Enable or disable a source without discarding its trusted sequence history.
    pub fn enable_source(&mut self, name: &str, enabled: bool) -> Result<(), Error> {
        self.change_source(name, |s| s.enabled = enabled)
    }
    /// Set the source resolution priority; smaller numbers win.
    pub fn prioritize_source(&mut self, name: &str, priority: u32) -> Result<(), Error> {
        self.change_source(name, |s| s.priority = priority)
    }
    fn change_source(&mut self, name: &str, change: impl FnOnce(&mut Source)) -> Result<(), Error> {
        let mut sources = self.config.sources.clone();
        let source = sources
            .iter_mut()
            .find(|s| s.name == name)
            .ok_or_else(|| Error::Invalid(format!("unknown source {name}")))?;
        change(source);
        self.save_sources(sources)
    }
    fn save_sources(&mut self, sources: Vec<Source>) -> Result<(), Error> {
        let config = Config { sources };
        atomic_write(
            &self.paths.config.join("sources.json"),
            &serde_json::to_vec_pretty(&config)?,
        )?;
        self.config = config;
        Ok(())
    }
    pub(crate) fn source(&self, name: &str) -> Result<&Source, Error> {
        self.config
            .sources
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| Error::Invalid(format!("unknown source {name}; run tornad source list")))
    }
}

impl Client {
    /// Whether Studio should start the background seeder for this home.
    /// Keep the original default for new homes. An invalid preference is never consent.
    pub fn background_sharing(&self) -> Result<bool, Error> {
        match std::fs::read(self.paths.config.join("background-sharing.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(e) => Err(e.into()),
        }
    }

    /// Persist the desktop switch independently of the signed sources and CLI sessions.
    pub fn set_background_sharing(&self, on: bool) -> Result<(), Error> {
        atomic_write(
            &self.paths.config.join("background-sharing.json"),
            &serde_json::to_vec(&on)?,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_choice_survives_reopen_and_is_scoped_to_one_home() {
        let home = tempfile::tempdir().unwrap();
        let paths = Paths::at(home.path());
        let client = Client::open(paths.clone(), true).unwrap();
        assert!(client.background_sharing().unwrap());
        client.set_background_sharing(false).unwrap();
        drop(client);
        let mut client = Client::open(paths.clone(), true).unwrap();
        client.enable_source(OFFICIAL_SOURCE, false).unwrap();
        assert!(!client.background_sharing().unwrap());
        let other = Client::open(Paths::at(&home.path().join("other")), true).unwrap();
        assert!(other.background_sharing().unwrap());
        std::fs::write(paths.config.join("background-sharing.json"), b"broken").unwrap();
        assert!(client.background_sharing().is_err());
        client.set_background_sharing(true).unwrap();
        assert!(client.background_sharing().unwrap());
    }
}
