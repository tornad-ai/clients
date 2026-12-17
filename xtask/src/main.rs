//! Reproducible developer fixtures. Never use the fixture signing key in production.
use std::path::PathBuf;
use tornad_catalog::Entry;
use tornad_client::sign_catalog;
use tornad_core::{ContentId, FIXTURE_SECRET, Manifest, ModelFile};
use tornad_net::Node;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        anyhow::bail!(
            "usage: cargo run -p xtask -- fixture DIRECTORY [--model DIR --name NS/NAME] | serve DIRECTORY [--public]"
        );
    }
    let directory = PathBuf::from(&args[1]);
    match args[0].as_str() {
        "fixture" => {
            std::fs::create_dir_all(&directory)?;
            if directory.join("catalog.sqlite").exists() {
                anyhow::bail!("fixture already exists; use a new directory");
            }
            let node = Node::open(&directory.join("node"), true).await?;
            let result=async {
                let manifest = match flag(&args, "--model") {
                    Some(model) => {
                        let name = flag(&args, "--name").ok_or_else(|| anyhow::anyhow!("--model needs --name NS/NAME"))?;
                        let files = model_files(&node, &PathBuf::from(model)).await?;
                        Manifest { v:1, name:name.parse()?, version:"fixture-1".into(), license:"other".into(), description:format!("Transfer test fixture built from {model}"), files, upstream:None }
                    }
                    None => {
                        let bytes=b"tornad integration fixture\n";
                        let hash=node.import_bytes(bytes).await?;
                        Manifest { v:1, name:"Demo/Tiny".parse()?, version:"fixture-1".into(), license:"CC0-1.0".into(), description:"Tiny deterministic transport fixture, not an executable model".into(), files:vec![ModelFile { path:"weights.bin".into(), size:bytes.len() as u64, hash }], upstream:None }
                    }
                };
                let id=node.import_bytes(&manifest.bytes()?).await?;
                let provider:ContentId=node.id().parse()?;
                let entries=[Entry { metadata: None, manifest:manifest.clone(),providers:vec![provider],published:1 }];
                let signed=sign_catalog(&node, &entries, vec![provider], 1, &FIXTURE_SECRET).await?;
                let public=ContentId::from_bytes(tornad_core::public_key(&FIXTURE_SECRET));
                std::fs::write(directory.join("catalog.sqlite"),signed.snapshot)?;
                std::fs::write(directory.join("source.packet"),signed.packet)?;
                std::fs::write(directory.join("source-key.txt"),public.to_string())?;
                std::fs::write(directory.join("manifest.json"),manifest.bytes()?)?;
                std::fs::write(directory.join("model-id.txt"),id.share_id())?;
                println!("{}",serde_json::json!({"source_key":public,"model":id.share_id(),"directory":directory}));
                Ok::<_,anyhow::Error>(())
            }.await;
            let shutdown = node.shutdown().await;
            result?;
            shutdown?;
        }
        "serve" => {
            if !directory.join("source.packet").is_file() {
                anyhow::bail!("run fixture first");
            }
            let public = args.iter().any(|a| a == "--public");
            let node = Node::open(&directory.join("node"), !public).await?;
            if public {
                node.online().await;
            }
            let address = node.address()?;
            std::fs::write(directory.join("address.json"), &address)?;
            println!("{address}");
            tokio::signal::ctrl_c().await?;
            node.shutdown().await?;
        }
        _ => anyhow::bail!("expected fixture or serve"),
    }
    Ok(())
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// Retain every non-hidden file under `root` by hard link, so a multi-gigabyte model is not
/// copied a second time on the same volume.
async fn model_files(node: &Node, root: &std::path::Path) -> anyhow::Result<Vec<ModelFile>> {
    let mut files = Vec::new();
    for (path, file) in tornad_client::walk(root)? {
        files.push(tornad_client::retain(node, &path, &file).await?);
    }
    Ok(files)
}
