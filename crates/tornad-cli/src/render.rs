use tornad_client::{Installed, SearchHit, SourceView};

fn safe(value: &str) -> String {
    value.chars().filter(|c| !c.is_control()).collect()
}
pub(crate) fn search(hits: &[SearchHit]) -> String {
    if hits.is_empty() {
        return "No models found. Add a source and run tornad sync.\n".into();
    }
    hits.iter()
        .enumerate()
        .rev()
        .map(|(i, h)| {
            format!(
                "{:>3}  {}@{}  [{}]  {}\n",
                i + 1,
                h.entry.manifest.name,
                safe(&h.entry.manifest.version),
                h.source,
                h.id.share_id()
            )
        })
        .collect()
}
pub(crate) fn info(hit: &SearchHit) -> String {
    let m = &hit.entry.manifest;
    let mut result = format!(
        "{}@{}\n{}\nSource: {}\nLicense: {}\n{}\n",
        m.name,
        safe(&m.version),
        hit.id.share_id(),
        hit.source,
        safe(&m.license),
        safe(&m.description)
    );
    if let Some(metadata) = &hit.entry.metadata {
        if let Some(task) = metadata.task {
            result.push_str(&format!("Task: {}\n", task.as_str()));
        }
        result.push_str(&format!(
            "Tags: {}\nFormats: {}\n",
            metadata.tags.join(", "),
            metadata.formats.join(", ")
        ));
        if let Some(count) = metadata.parameters {
            result.push_str(&format!("Parameters: {count}\n"));
        }
        if let Some(bytes) = metadata.min_memory_bytes {
            result.push_str(&format!("Minimum memory: {bytes} bytes\n"));
        }
        if let Some(path) = &metadata.readme_path {
            result.push_str(&format!("README: {path}\n"));
        }
    }
    if let Some(publisher) = &hit.publisher {
        result.push_str(&format!(
            "Publisher: {}\n",
            safe(publisher.display_name.as_deref().unwrap_or_default())
        ));
    }
    if let Some(homepage) = &hit.source_info.homepage {
        result.push_str(&format!("Homepage: {}\n", safe(homepage)));
    }
    for file in &m.files {
        result.push_str(&format!(
            "  {}  {} bytes  {}\n",
            file.path, file.size, file.hash
        ));
    }
    for provider in &hit.entry.providers {
        result.push_str(&format!("Provider: {provider}\n"));
    }
    result
}
pub(crate) fn sources(sources: &[SourceView]) -> String {
    if sources.is_empty() {
        return "No sources configured. Use tornad source add <name> <public-key>.\n".into();
    }
    sources
        .iter()
        .map(|s| {
            format!(
                "{}  priority={}  {}  {}\n",
                s.name,
                s.priority,
                if s.enabled { "enabled" } else { "disabled" },
                s.public_key
            )
        })
        .collect()
}
/// How much of a model is installed, unless all of it is.
pub(crate) fn part(entry: &Installed) -> Option<String> {
    let files = entry.files.as_ref()?;
    Some(format!(
        "{} of {} files",
        files.len(),
        entry.manifest.files.len()
    ))
}
pub(crate) fn installed(entries: &[Installed]) -> String {
    if entries.is_empty() {
        return "No models installed.\n".into();
    }
    entries
        .iter()
        .map(|e| {
            format!(
                "{}@{}  {}{}  {}  {}\n",
                e.manifest.name,
                safe(&e.manifest.version),
                part(e).map(|part| part + "  ").unwrap_or_default(),
                if e.shared == Some(true) {
                    "sharing enabled"
                } else {
                    "sharing off"
                },
                e.id.share_id(),
                e.path.display()
            )
        })
        .collect()
}
#[cfg(test)]
mod tests {
    #[test]
    fn empty_views_are_actionable() {
        insta::assert_snapshot!(super::search(&[]), @"No models found. Add a source and run tornad sync.");
        insta::assert_snapshot!(super::installed(&[]), @"No models installed.");
    }
    #[test]
    fn a_part_of_a_model_says_so() {
        let file = |path: &str| tornad_client::ModelFile {
            path: path.into(),
            size: 1,
            hash: tornad_client::ContentId::of(path.as_bytes()),
        };
        let manifest = tornad_client::Manifest {
            v: 1,
            name: "Demo/Model".parse().unwrap(),
            version: "1".into(),
            license: "MIT".into(),
            description: String::new(),
            files: vec![file("a.gguf"), file("b.gguf")],
            upstream: None,
        };
        let mut entry = tornad_client::Installed {
            id: tornad_client::ContentId::of(b"id"),
            manifest,
            path: "/models/demo".into(),
            managed: true,
            shared: Some(true),
            files: Some(vec!["a.gguf".into()]),
        };
        let line = |entry: &tornad_client::Installed| super::installed(std::slice::from_ref(entry));
        assert!(line(&entry).starts_with("Demo/Model@1  1 of 2 files  sharing enabled  tornad:"));
        entry.files = None;
        assert!(line(&entry).starts_with("Demo/Model@1  sharing enabled  tornad:"));
    }
    #[test]
    fn terminal_control_sequences_cannot_be_injected() {
        assert_eq!(super::safe("ok\x1b[31m\n"), "ok[31m");
    }
}
