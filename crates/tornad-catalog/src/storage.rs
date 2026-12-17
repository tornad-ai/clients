use crate::{Catalog, Error};
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use tornad_core::ContentId;

/// Write and sync a temporary file, then atomically replace its destination.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::Invalid("output needs a parent directory".into()))?;
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| Error::Io(e.error))?;
    #[cfg(unix)]
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}

/// Validate and store an immutable snapshot by hash. Activation is a separate atomic pointer write.
pub fn install_snapshot(
    directory: &Path,
    bytes: &[u8],
    expected: ContentId,
) -> Result<PathBuf, Error> {
    if bytes.len() > 256 * 1024 * 1024 || ContentId::of(bytes) != expected {
        return Err(Error::Invalid(
            "snapshot exceeds 256 MiB or does not match its signed hash".into(),
        ));
    }
    std::fs::create_dir_all(directory)?;
    let mut tmp = tempfile::NamedTempFile::new_in(directory)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    Catalog::open(tmp.path())?.validate()?;
    let dest = directory.join(format!("{expected}.sqlite"));
    tmp.persist(&dest).map_err(|e| Error::Io(e.error))?;
    Ok(dest)
}
