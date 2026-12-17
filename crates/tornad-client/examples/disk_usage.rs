//! Reproducible four-shard disk measurement; uses local iroh only.
#![allow(clippy::unwrap_used)]
use std::{io::Write, path::Path};
use tornad_client::{Client, ContentId, Manifest, ModelFile, Paths};
use tornad_net::Node;
fn usage(path: &Path) -> std::io::Result<(u64, u64)> {
    unique_usage(path, &mut std::collections::BTreeSet::new())
}
fn unique_usage(
    path: &Path,
    seen: &mut std::collections::BTreeSet<(u64, u64)>,
) -> std::io::Result<(u64, u64)> {
    let mut total = (0, 0);
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let n = if meta.is_dir() {
            unique_usage(&entry.path(), seen)?
        } else {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if !seen.insert((meta.dev(), meta.ino())) {
                    continue;
                }
                (meta.len(), meta.blocks() * 512)
            }
            #[cfg(not(unix))]
            {
                (meta.len(), meta.len())
            }
        };
        total.0 += n.0;
        total.1 += n.1;
    }
    Ok(total)
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let home = root.path().join("receiver");
    let source = Node::open(&root.path().join("source"), true).await?;
    let mut files = Vec::new();
    let mut state = 42u64;
    for shard in 0..4 {
        let path = root.path().join("input");
        let mut file = std::fs::File::create(&path)?;
        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0; 1024 * 1024];
        for _ in 0..256 {
            for chunk in buffer.chunks_exact_mut(8) {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                chunk.copy_from_slice(&state.to_le_bytes());
            }
            file.write_all(&buffer)?;
            hasher.update(&buffer);
        }
        file.sync_all()?;
        drop(file);
        let hash = ContentId::from_bytes(*hasher.finalize().as_bytes());
        source.import_file(&path, hash).await?;
        std::fs::remove_file(path)?;
        files.push(ModelFile {
            path: format!("transformer/model-{shard:05}.safetensors"),
            size: 256 * 1024 * 1024,
            hash,
        });
    }
    let manifest = Manifest {
        v: 1,
        name: "fixture/Gigabyte".parse()?,
        version: "v1".into(),
        license: "MIT".into(),
        description: "Four deterministic, non-sparse 256 MiB shards".into(),
        files,
        upstream: None,
    };
    let id = source.import_bytes(&manifest.bytes()?).await?;
    let client = Client::open(Paths::at(&home), true)?;
    let start = std::time::Instant::now();
    let installed = client
        .get(&id.share_id(), None, &[source.address()?], None, |_| {})
        .await?;
    println!(
        "payload_bytes={} elapsed_seconds={:.3}",
        manifest.total_size()?,
        start.elapsed().as_secs_f64()
    );
    println!(
        "store_logical_allocated={:?}",
        usage(&home.join("data/node"))?
    );
    println!("export_logical_allocated={:?}", usage(&installed.path)?);
    println!("receiver_unique_logical_allocated={:?}", usage(&home)?);
    source.shutdown().await?;
    Ok(())
}
