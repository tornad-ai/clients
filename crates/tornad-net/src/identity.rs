use crate::Error;
use iroh::SecretKey;
use std::{io::Write, path::Path};

pub(crate) fn load_or_create(path: &Path) -> Result<SecretKey, Error> {
    if !path.exists() {
        match write_new(path, &SecretKey::generate().to_bytes()) {
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            result => result?,
        }
    }
    Ok(SecretKey::from_bytes(&read_secret(path, "node key")?))
}
/// Create a new source signing key at `path` (mode 0600, never overwritten) and return its
/// secret bytes.
pub fn create_source_key(path: &Path) -> Result<[u8; 32], Error> {
    let secret = SecretKey::generate().to_bytes();
    write_new(path, &secret)?;
    Ok(secret)
}
/// Read a source signing key written by [`create_source_key`].
pub fn read_source_key(path: &Path) -> Result<[u8; 32], Error> {
    read_secret(path, "source key")
}
fn write_new(path: &Path, secret: &[u8; 32]) -> Result<(), Error> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(secret)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}
fn read_secret(path: &Path, label: &str) -> Result<[u8; 32], Error> {
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.is_file() {
        return Err(Error::Invalid(format!("{label} must be a regular file")));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(Error::Invalid(format!(
                "{label} permissions are too broad; run chmod 600 {}",
                path.display()
            )));
        }
    }
    std::fs::read(path)?.try_into().map_err(|_| {
        Error::Invalid(format!(
            "{label} must contain exactly 32 bytes; restore it from backup"
        ))
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_survives_restart_and_corruption_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("node.key");
        let first = load_or_create(&path).unwrap();
        assert_eq!(first.to_bytes(), load_or_create(&path).unwrap().to_bytes());
        std::fs::write(&path, b"bad").unwrap();
        assert!(load_or_create(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"bad");
    }
    #[test]
    fn source_keys_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.key");
        let secret = create_source_key(&path).unwrap();
        assert_eq!(read_source_key(&path).unwrap(), secret);
        assert!(create_source_key(&path).is_err());
        assert_eq!(read_source_key(&path).unwrap(), secret);
    }
}
