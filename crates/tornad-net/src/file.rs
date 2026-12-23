//! Local files, read in small steps so that stopping does not wait for the end of a large one.
use std::{fs::Metadata, io, path::Path};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncWriteExt, BufReader},
};
use tornad_core::ContentId;

const STEP: usize = 1024 * 1024;
/// Free space that a download or a copy leaves, so that the system keeps room to work.
const SPARE: u64 = 1_000_000_000;

/// Refuse to fill the volume of `folder`.
pub fn check_space(folder: &Path, needed: u64) -> Result<(), crate::Error> {
    let free = fs4::available_space(folder)?;
    if needed.saturating_add(SPARE) <= free {
        return Ok(());
    }
    let [needed, free, spare] =
        [needed, free, SPARE].map(|bytes| format!("{:.1} GB", bytes as f64 / 1e9));
    Err(crate::Error::Invalid(format!(
        "not enough disk space: it needs {needed}, {free} is free and {spare} stays spare"
    )))
}

/// Which file it is, and when it last changed. All links to a file have the same.
#[cfg(unix)]
pub type FileState = (u64, u64, i64, i64);
/// Which file it is, and when it last changed. All links to a file have the same.
#[cfg(not(unix))]
pub type FileState = (std::time::SystemTime, std::time::SystemTime);

/// The state to compare with a later one, or with that of another path.
#[cfg(unix)]
pub fn file_state(metadata: &Metadata) -> Option<FileState> {
    use std::os::unix::fs::MetadataExt;
    // Not the modification date. Programs can set it, and macOS leaves it as it is when a
    // program writes through a memory map.
    let changed = (metadata.ctime(), metadata.ctime_nsec());
    Some((metadata.dev(), metadata.ino(), changed.0, changed.1))
}
/// The state to compare with a later one, or with that of another path.
#[cfg(not(unix))]
pub fn file_state(metadata: &Metadata) -> Option<FileState> {
    Some((metadata.created().ok()?, metadata.modified().ok()?))
}

/// The hash of the rest of a file.
pub async fn hash_file(mut file: File) -> io::Result<ContentId> {
    let (mut hasher, mut buffer) = (blake3::Hasher::new(), vec![0; STEP]);
    loop {
        let count = file.read(&mut buffer).await?;
        if count == 0 {
            return Ok(ContentId::from_bytes(*hasher.finalize().as_bytes()));
        }
        hasher.update(&buffer[..count]);
    }
}

pub(crate) async fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let mut from = BufReader::with_capacity(STEP, File::open(from).await?);
    let mut to = File::create(to).await?;
    tokio::io::copy_buf(&mut from, &mut to).await?;
    to.flush().await
}
