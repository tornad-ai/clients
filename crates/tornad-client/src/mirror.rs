//! Mirror a tree of Hugging Face snapshots (`<author>/<repo>`, from `hf download --local-dir`)
//! into the node store, writing one JSONL report line per repository.
use crate::{Client, Entry, Error, Event};
use std::{
    collections::BTreeSet,
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
};
use tornad_core::{ContentId, Manifest, ModelFile, ModelMetadata, Task, Upstream, validate_path};
use tornad_net::Node;
use yaml_rust2::Yaml;

/// Formats that run no code when loaded. Pickle, archives and scripts stay out.
const ALLOWED: &[&str] = &[
    "safetensors",
    "gguf",
    "onnx",
    "json",
    "md",
    "txt",
    "yaml",
    "yml",
    "toml",
    "jinja",
    "csv",
    "png",
    "jpg",
    "jpeg",
    "webp",
    "gif",
    "mp4",
    "webm",
];
const LEGAL: &[&str] = &["LICENSE", "LICENCE", "NOTICE", "COPYING"];

/// One report line: a mirrored entry with the files left out, or a repository that failed.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum MirrorLine {
    /// Ready to import; providers hold this node only.
    Mirrored {
        /// Protocol version, currently 1.
        v: u32,
        /// Manifest identity: BLAKE3 of its canonical bytes.
        id: ContentId,
        /// Catalog entry with publication order 0, assigned by the importer.
        entry: Box<Entry>,
        /// Files refused by the format policy, with the reason.
        refused: Vec<Refused>,
    },
    /// The repository was not mirrored.
    Failed {
        /// Protocol version, currently 1.
        v: u32,
        /// `<author>/<repo>` as found on disk.
        repo: String,
        /// Why it failed.
        error: String,
    },
}
/// A file left out of a mirrored manifest.
#[derive(Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Refused {
    /// Path relative to the repository.
    pub path: String,
    /// Policy reason.
    pub reason: String,
}
/// Counts for one mirror run.
#[derive(Debug, Default, serde::Serialize)]
pub struct MirrorSummary {
    /// Repositories written as entries during this run.
    pub mirrored: usize,
    /// Repositories already in the report at the same revision.
    pub skipped: usize,
    /// Repositories written as failures.
    pub failed: usize,
}

impl Client {
    /// Mirror every `<author>/<repo>` under `root`, appending to `report`. A rerun skips the
    /// repositories already mirrored at the same revision and retries the failed ones.
    pub async fn mirror(
        &self,
        root: &Path,
        report: &Path,
        mut emit: impl FnMut(Event),
    ) -> Result<MirrorSummary, Error> {
        let node = Node::restricted(&self.paths.node(), self.local_only).await?;
        let result = async {
            same_volume(root, &self.paths.node())?;
            let provider: ContentId = node.id().parse()?;
            let done = mirrored(report)?;
            let mut out = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(report)?;
            let mut summary = MirrorSummary::default();
            for (repo, dir) in repositories(root)? {
                let line = match revision(&dir) {
                    Ok(rev) if done.contains(&(repo.clone(), rev.clone())) => {
                        summary.skipped += 1;
                        continue;
                    }
                    Ok(rev) => {
                        match mirror_repo(&node, &repo, &rev, &dir, provider, &mut emit).await {
                            Ok((entry, refused)) => MirrorLine::Mirrored {
                                v: 1,
                                id: entry.manifest.id()?,
                                entry: Box::new(entry),
                                refused,
                            },
                            Err(e) => failed(repo, e),
                        }
                    }
                    Err(e) => failed(repo, e),
                };
                match &line {
                    MirrorLine::Mirrored { .. } => summary.mirrored += 1,
                    MirrorLine::Failed { repo, error, .. } => {
                        summary.failed += 1;
                        emit(Event::Warning {
                            message: format!("{repo}: {error}"),
                        });
                    }
                }
                // One durable line per repository: an interrupted run loses at most one.
                writeln!(out, "{}", serde_json::to_string(&line)?)?;
                out.sync_data()?;
            }
            Ok(summary)
        }
        .await;
        node.shutdown().await?;
        result
    }
}
fn failed(repo: String, e: Error) -> MirrorLine {
    MirrorLine::Failed {
        v: 1,
        repo,
        error: e.to_string(),
    }
}
async fn mirror_repo(
    node: &Node,
    repo: &str,
    revision: &str,
    dir: &Path,
    provider: ContentId,
    emit: &mut impl FnMut(Event),
) -> Result<(Entry, Vec<Refused>), Error> {
    let (kept, refused) = collect(dir)?;
    let size = kept.iter().try_fold(0u64, |sum, (_, file)| {
        Ok::<_, Error>(sum + std::fs::metadata(file)?.len())
    })?;
    emit(Event::Started {
        name: repo.into(),
        size,
    });
    let card = readme_card(dir);
    let mut files = Vec::new();
    for (path, file) in &kept {
        files.push(retain(node, path, file).await?);
    }
    let manifest = Manifest {
        v: 1,
        name: repo.parse()?,
        version: revision.into(),
        license: card.license.clone().unwrap_or_else(|| "unknown".into()),
        description: format!("Mirror of {repo} from Hugging Face"),
        files,
        upstream: Some(Upstream {
            repo: repo.into(),
            revision: revision.into(),
        }),
    };
    let entry = Entry {
        metadata: Some(metadata(&manifest, card)),
        manifest,
        providers: vec![provider],
        published: 0,
    };
    entry.validate()?;
    emit(Event::Finished { name: repo.into() });
    Ok((entry, refused))
}

/// Relative path and absolute path of a file kept for a manifest.
pub(crate) type Kept = (String, PathBuf);
/// Files of a model directory that pass the format policy, and the ones refused with why.
pub(crate) fn collect(dir: &Path) -> Result<(Vec<Kept>, Vec<Refused>), Error> {
    let mut kept = Vec::new();
    let mut refused = Vec::new();
    for (path, file) in walk(dir)? {
        match classify(&path).and_then(|()| magic(&path, &file)) {
            Ok(()) => kept.push((path, file)),
            Err(reason) => refused.push(Refused {
                path,
                reason: reason.into(),
            }),
        }
    }
    Ok((kept, refused))
}
/// Catalog metadata from the card and the weight formats present.
pub(crate) fn metadata(manifest: &Manifest, card: Card) -> ModelMetadata {
    let formats: BTreeSet<_> = manifest
        .files
        .iter()
        .filter_map(|f| extension(&f.path))
        .filter(|e| ["safetensors", "gguf", "onnx"].contains(&e.as_str()))
        .collect();
    ModelMetadata {
        task: card.task,
        tags: card.tags,
        formats: formats.into_iter().collect(),
        readme_path: manifest
            .files
            .iter()
            .any(|f| f.path == "README.md")
            .then(|| "README.md".to_string()),
        ..Default::default()
    }
}
/// The card header of `dir/README.md`, empty when there is none.
pub(crate) fn readme_card(dir: &Path) -> Card {
    let path = dir.join("README.md");
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024)
    {
        return Card::default();
    }
    match std::fs::read_to_string(path) {
        Ok(text) => card(&text),
        Err(_) => Card::default(),
    }
}
/// The license a model card declares, if any; push asks for one otherwise.
pub fn readme_license(dir: &Path) -> Option<String> {
    readme_card(dir).license
}
/// Hash a file and keep it in the store by hard link, so the payload is never copied.
pub async fn retain(node: &Node, path: &str, file: &Path) -> Result<ModelFile, Error> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(std::fs::File::open(file)?)?;
    let hash = ContentId::from_bytes(*hasher.finalize().as_bytes());
    node.retain_file(file, hash).await?;
    Ok(ModelFile {
        size: std::fs::metadata(file)?.len(),
        path: path.into(),
        hash,
    })
}
/// Regular files under `root` as (relative forward-slash path, absolute path), sorted.
/// Dot paths such as `.cache` and `.gitattributes` are skipped.
pub fn walk(root: &Path) -> Result<Vec<(String, PathBuf)>, Error> {
    let mut pending = vec![root.to_path_buf()];
    let mut files = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
            {
                continue;
            }
            let kind = std::fs::symlink_metadata(&path)?.file_type();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| Error::Invalid("walked outside the root".into()))?
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push((relative, path));
            }
        }
    }
    files.sort();
    Ok(files)
}
fn repositories(root: &Path) -> Result<Vec<(String, PathBuf)>, Error> {
    let mut repos = Vec::new();
    for author in std::fs::read_dir(root)? {
        let author = author?.path();
        if !author.is_dir() || hidden(&author) {
            continue;
        }
        for repo in std::fs::read_dir(&author)? {
            let repo = repo?.path();
            if repo.is_dir() && !hidden(&repo) {
                let name = format!(
                    "{}/{}",
                    author.file_name().unwrap_or_default().to_string_lossy(),
                    repo.file_name().unwrap_or_default().to_string_lossy()
                );
                repos.push((name, repo));
            }
        }
    }
    repos.sort();
    Ok(repos)
}
fn hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}
/// Hard links cannot cross devices, and btrfs gives each subvolume its own. Without this
/// check, retain_file falls back to copying and a 1.4 TiB tree fills the disk.
fn same_volume(root: &Path, store: &Path) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if std::fs::metadata(root)?.dev() != std::fs::metadata(store)?.dev() {
            return Err(Error::Invalid(format!(
                "{} and the node store {} are on different volumes; set --home inside the same volume so files are linked, not copied",
                root.display(),
                store.display()
            )));
        }
    }
    Ok(())
}
/// (repo, revision) pairs already mirrored in an existing report.
fn mirrored(report: &Path) -> Result<BTreeSet<(String, String)>, Error> {
    let mut done = BTreeSet::new();
    let file = match std::fs::File::open(report) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(done),
        Err(e) => return Err(e.into()),
    };
    for line in std::io::BufReader::new(file).lines() {
        if let Ok(MirrorLine::Mirrored { entry, .. }) = serde_json::from_str(&line?) {
            done.insert((entry.manifest.name.to_string(), entry.manifest.version));
        }
    }
    Ok(done)
}
/// The mirrored entries of a report, each checked against the id it was recorded with.
pub(crate) fn report_entries(report: &Path) -> Result<Vec<Entry>, Error> {
    let mut entries = Vec::new();
    for line in std::io::BufReader::new(std::fs::File::open(report)?).lines() {
        let MirrorLine::Mirrored { id, entry, .. } = serde_json::from_str(&line?)? else {
            continue;
        };
        if entry.manifest.id()? != id {
            return Err(Error::Invalid(format!(
                "{}: report id {id} does not match its manifest",
                entry.manifest.name
            )));
        }
        entries.push(*entry);
    }
    Ok(entries)
}
/// The commit recorded by `hf download` for every file of the snapshot. Mixed commits mean
/// a partial update, which would mirror files that never coexisted upstream.
fn revision(dir: &Path) -> Result<String, Error> {
    let cache = dir.join(".cache/huggingface/download");
    let mut revisions = BTreeSet::new();
    let mut pending = vec![cache];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "metadata") {
                let text = std::fs::read_to_string(&path)?;
                if let Some(commit) = text.lines().next().filter(|c| !c.trim().is_empty()) {
                    revisions.insert(commit.trim().to_string());
                }
            }
        }
    }
    match revisions.len() {
        1 => Ok(revisions.into_iter().next().unwrap_or_default()),
        0 => Err(Error::Invalid(
            "no hf download metadata, revision unknown".into(),
        )),
        n => Err(Error::Invalid(format!(
            "files come from {n} different revisions"
        ))),
    }
}

/// Fields read from a Hugging Face model card header.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Card {
    pub(crate) license: Option<String>,
    task: Option<Task>,
    tags: Vec<String>,
}
/// Read the YAML header of a model card. A malformed header yields an empty card.
fn card(readme: &str) -> Card {
    let Some(header) = readme
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("\n---").map(|(header, _)| header))
    else {
        return Card::default();
    };
    let Ok(docs) = yaml_rust2::YamlLoader::load_from_str(header) else {
        return Card::default();
    };
    let Some(doc) = docs.first().filter(|d| d.as_hash().is_some()) else {
        return Card::default();
    };
    let text = |key: &str| {
        doc[key]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let tags = match &doc["tags"] {
        Yaml::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Yaml::String(s) => vec![s.clone()],
        _ => Vec::new(),
    };
    Card {
        license: text("license").filter(|l| l.len() <= 1024),
        // Many LoRA cards carry the pipeline only as a tag.
        task: text("pipeline_tag").and_then(|t| task(&t)).or_else(|| {
            tags.iter()
                .filter_map(|t| task(t))
                .find(|t| *t != Task::Other)
        }),
        tags: labels(&tags),
    }
}
/// Map a Hugging Face `pipeline_tag` onto the closed catalog vocabulary.
fn task(pipeline: &str) -> Option<Task> {
    Some(match pipeline {
        "text-generation" | "text2text-generation" => Task::TextGeneration,
        "text-to-image"
        | "image-to-image"
        | "image-text-to-image"
        | "unconditional-image-generation" => Task::Image,
        "text-to-video" | "image-to-video" | "image-text-to-video" | "video-to-video" => {
            Task::Video
        }
        "text-to-speech" | "text-to-audio" | "automatic-speech-recognition" | "audio-to-audio" => {
            Task::Speech
        }
        "image-text-to-text" | "visual-question-answering" | "image-to-text" => {
            Task::VisionLanguage
        }
        "" => return None,
        _ => Task::Other,
    })
}
/// Catalog labels from Hugging Face tags: namespaced tags (`base_model:…`, `license:…`) are
/// dropped, the rest lowercased with other characters turned into '-'.
fn labels(tags: &[String]) -> Vec<String> {
    let mut out = BTreeSet::new();
    for tag in tags.iter().filter(|t| !t.contains(':')) {
        let label: String = tag
            .trim()
            .to_ascii_lowercase()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let label = label.trim_matches(['-', '_']).to_string();
        if !label.is_empty() && label.len() <= 64 {
            out.insert(label);
        }
    }
    out.into_iter().take(64).collect()
}
fn extension(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| ext.to_ascii_lowercase())
}
/// Accept a portable path whose format is on the allowlist.
fn classify(path: &str) -> Result<(), &'static str> {
    validate_path(path).map_err(|_| "non-portable path")?;
    let name = path.rsplit('/').next().unwrap_or(path);
    match extension(path) {
        Some(ext) if ALLOWED.contains(&ext.as_str()) => Ok(()),
        None if LEGAL.contains(&name.to_ascii_uppercase().as_str()) => Ok(()),
        _ => Err("format not allowed"),
    }
}
/// Weight files must start like their extension says, so a renamed pickle is refused.
fn magic(path: &str, file: &Path) -> Result<(), &'static str> {
    let expected = match extension(path).as_deref() {
        Some("safetensors") => Header::Safetensors,
        Some("gguf") => Header::Gguf,
        _ => return Ok(()),
    };
    let mut head = [0u8; 9];
    let mut f = std::fs::File::open(file).map_err(|_| "unreadable file")?;
    f.read_exact(&mut head)
        .map_err(|_| "file too short for its format")?;
    let ok = match expected {
        Header::Gguf => head.starts_with(b"GGUF"),
        // An 8-byte little-endian JSON header length, then the JSON object.
        Header::Safetensors => {
            let len = u64::from_le_bytes(head[..8].try_into().unwrap_or_default());
            (2..=100 * 1024 * 1024).contains(&len) && head[8] == b'{'
        }
    };
    ok.then_some(()).ok_or("header does not match the format")
}
enum Header {
    Safetensors,
    Gguf,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn card_reads_license_task_and_labels() {
        let readme = "---\nlicense: apache-2.0\ntags:\n  - uncensored\n  - qwen3.8\n  - base_model:adapter:Qwen/Qwen3.8\n  - not-for-all-audiences\npipeline_tag: image-text-to-text\n---\n# Model\n";
        assert_eq!(
            card(readme),
            Card {
                license: Some("apache-2.0".into()),
                task: Some(Task::VisionLanguage),
                tags: vec![
                    "not-for-all-audiences".into(),
                    "qwen3-8".into(),
                    "uncensored".into()
                ],
            }
        );
        assert_eq!(
            card("---\nlicense: \"other\"\ntags: lora\n---\n")
                .license
                .as_deref(),
            Some("other")
        );
        assert_eq!(card("---\nlicense: [unterminated\n---\n"), Card::default());
        assert_eq!(card("# No header\n"), Card::default());
        let lora = card("---\ntags: [lora, text-to-image]\n---\n");
        assert_eq!(lora.task, Some(Task::Image));
    }
    #[test]
    fn pipeline_tags_map_to_catalog_tasks() {
        assert_eq!(task("text-to-image"), Some(Task::Image));
        assert_eq!(task("image-text-to-video"), Some(Task::Video));
        assert_eq!(task("text-generation"), Some(Task::TextGeneration));
        assert_eq!(task("mask-generation"), Some(Task::Other));
        assert_eq!(task(""), None);
    }
    #[test]
    fn allowlist_refuses_pickle_archives_and_scripts() {
        for ok in [
            "model.safetensors",
            "sub/x.GGUF",
            "README.md",
            "LICENSE",
            "assets/a.png",
        ] {
            assert_eq!(classify(ok), Ok(()), "{ok}");
        }
        for bad in [
            "sam3.pt",
            "pytorch_model.bin",
            "loras.zip",
            "run.py",
            "go.sh",
            "a.ckpt",
            "x.svg",
            "Makefile",
        ] {
            assert_eq!(classify(bad), Err("format not allowed"), "{bad}");
        }
        assert_eq!(classify("café.safetensors"), Err("non-portable path"));
    }
    #[test]
    fn renamed_pickle_fails_the_header_check() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("w.safetensors");
        std::fs::write(&fake, b"\x80\x02}q\x00(X\x05\x00\x00\x00").unwrap();
        assert_eq!(
            magic("w.safetensors", &fake),
            Err("header does not match the format")
        );
        let real = dir.path().join("r.safetensors");
        let mut bytes = 2u64.to_le_bytes().to_vec();
        bytes.extend_from_slice(b"{}");
        std::fs::write(&real, bytes).unwrap();
        assert_eq!(magic("r.safetensors", &real), Ok(()));
        let gguf = dir.path().join("m.gguf");
        std::fs::write(&gguf, b"GGUF\x03\x00\x00\x00\x00").unwrap();
        assert_eq!(magic("m.gguf", &gguf), Ok(()));
    }
    #[test]
    fn revision_must_be_single_and_recorded() {
        let dir = tempfile::tempdir().unwrap();
        assert!(revision(dir.path()).is_err());
        let cache = dir.path().join(".cache/huggingface/download/sub");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("a.metadata"), "abc123\netag\n1.0\n").unwrap();
        std::fs::write(cache.join("../b.metadata"), "abc123\netag\n2.0\n").unwrap();
        assert_eq!(revision(dir.path()).unwrap(), "abc123");
        std::fs::write(cache.join("../c.metadata"), "def456\n").unwrap();
        assert!(
            revision(dir.path())
                .unwrap_err()
                .to_string()
                .contains("2 different")
        );
    }
}
