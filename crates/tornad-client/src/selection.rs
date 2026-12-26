//! Which files of a model are installed. A model can hold several builds of the same weights,
//! and most people need one.
use crate::{ContentId, Error, Installed, Manifest, ModelFile, Paths};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};
use tornad_catalog::atomic_write;

/// Whether `pattern` covers all of `path`: `*` is any text, folders included, and `?` one
/// character. Neither can be part of a path. Case does not count, as paths never differ by it.
fn matches(pattern: &str, path: &str) -> bool {
    let (pattern, path) = (pattern.as_bytes(), path.as_bytes());
    let (mut p, mut at) = (0, 0);
    // The last star, and where the text after it was last looked for.
    let mut star = None;
    while at < path.len() {
        if pattern.get(p) == Some(&b'*') {
            star = Some((p, at));
            p += 1;
        } else if pattern
            .get(p)
            .is_some_and(|c| *c == b'?' || c.eq_ignore_ascii_case(&path[at]))
        {
            p += 1;
            at += 1;
        } else if let Some((after, from)) = star {
            star = Some((after, from + 1));
            p = after + 1;
            at = from + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

/// The files that at least one pattern matches. A pattern that matches nothing is a mistake,
/// which must show before a long download.
pub(crate) fn choose(manifest: &Manifest, patterns: &[String]) -> Result<Vec<ModelFile>, Error> {
    let name = &manifest.name;
    if patterns.is_empty() {
        return Err(Error::Invalid(format!(
            "choose at least one file of {name}"
        )));
    }
    // Studio sends paths, which can be many.
    let mut paths: HashMap<_, _> = manifest
        .files
        .iter()
        .map(|file| (file.path.to_ascii_lowercase(), false))
        .collect();
    for pattern in patterns {
        let mut found = false;
        if let Some(chosen) = paths.get_mut(&pattern.to_ascii_lowercase()) {
            (*chosen, found) = (true, true);
        } else if pattern.contains(['*', '?']) {
            for (path, chosen) in &mut paths {
                if matches(pattern, path) {
                    (*chosen, found) = (true, true);
                }
            }
        }
        if !found {
            return Err(Error::Invalid(format!(
                "no file of {name} matches {pattern}; run tornad info {name} to list them"
            )));
        }
    }
    let chosen = |file: &&ModelFile| paths.get(&file.path.to_ascii_lowercase()) == Some(&true);
    Ok(manifest.files.iter().filter(chosen).cloned().collect())
}

/// The paths to record once these files are there: none for a complete model.
pub(crate) fn record(manifest: &Manifest, there: &HashSet<String>) -> Option<Vec<String>> {
    let files = manifest.files.iter().map(|file| &file.path);
    let paths: Vec<_> = files
        .filter(|path| there.contains(*path))
        .cloned()
        .collect();
    (paths.len() < manifest.files.len()).then_some(paths)
}

/// The chosen files of one installation. They have their own file, because a client up to 0.3.0
/// refuses the whole registry for one unknown field. It reports these models as damaged instead.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    id: ContentId,
    path: PathBuf,
    files: Vec<String>,
}

impl Paths {
    fn selections_path(&self) -> PathBuf {
        self.data.join("installed-files.json")
    }
    /// Complete what the registry says. It has just been read, and is written after the
    /// selections, so each of its entries finds its own.
    pub(crate) fn read_selections(&self, installed: &mut [Installed]) -> Result<(), Error> {
        let bytes = match std::fs::read(self.selections_path()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let selections: Vec<Selection> = serde_json::from_slice(&bytes)?;
        for Selection { id, path, files } in selections {
            // A crash, or a client that does not know this file, can leave one behind.
            let Some(entry) = installed.iter_mut().find(|e| e.id == id && e.path == path) else {
                continue;
            };
            let there: HashSet<_> = files.into_iter().collect();
            let known = entry.manifest.files.iter();
            let known = known.filter(|file| there.contains(&file.path)).count();
            if known == 0 || known != there.len() {
                return Err(Error::Invalid(format!(
                    "{} names other files than {}",
                    self.selections_path().display(),
                    entry.manifest.name
                )));
            }
            entry.files = record(&entry.manifest, &there);
        }
        Ok(())
    }
    pub(crate) fn write_selections(&self, installed: &[Installed]) -> Result<(), Error> {
        let selections: Vec<_> = installed
            .iter()
            .filter_map(|entry| {
                Some(Selection {
                    id: entry.id,
                    path: entry.path.clone(),
                    files: entry.files.clone()?,
                })
            })
            .collect();
        let path = self.selections_path();
        if !selections.is_empty() || path.try_exists()? {
            atomic_write(&path, &serde_json::to_vec_pretty(&selections)?)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(paths: &[&str]) -> Manifest {
        Manifest {
            v: 1,
            name: "Demo/Model".parse().unwrap(),
            version: "1".into(),
            license: "MIT".into(),
            description: String::new(),
            files: paths
                .iter()
                .map(|path| ModelFile {
                    path: (*path).into(),
                    size: 1,
                    hash: ContentId::of(path.as_bytes()),
                })
                .collect(),
            upstream: None,
        }
    }

    #[test]
    fn patterns_cover_the_whole_path() {
        for (pattern, path, expected) in [
            ("*", "a/b.gguf", true),
            ("*Q4*", "Model-Q4_K_M.gguf", true),
            ("*q4_k_m.gguf", "Model-Q4_K_M.gguf", true),
            ("Model-Q?_K_M.gguf", "Model-Q4_K_M.gguf", true),
            ("vae/*", "vae/config.json", true),
            ("*.json", "vae/config.json", true),
            ("a*b*c", "aXbYbZc", true),
            ("a*b*c", "aXbYbZ", false),
            ("Model", "Model-Q4_K_M.gguf", false),
            ("*Q4", "Model-Q4_K_M.gguf", false),
            ("Model-Q4_K_M.gguf?", "Model-Q4_K_M.gguf", false),
            ("", "a", false),
        ] {
            assert_eq!(matches(pattern, path), expected, "{pattern} on {path}");
        }
    }

    #[test]
    fn a_choice_keeps_the_order_and_refuses_what_matches_nothing() {
        let model = manifest(&["README.md", "model-Q4.gguf", "model-Q6.gguf"]);
        let paths = |patterns: &[&str]| {
            let patterns: Vec<_> = patterns.iter().map(ToString::to_string).collect();
            let chosen = choose(&model, &patterns)?;
            Ok::<_, Error>(chosen.into_iter().map(|file| file.path).collect::<Vec<_>>())
        };
        assert_eq!(
            paths(&["model-q6.gguf", "*.md", "README.md"]).unwrap(),
            ["README.md", "model-Q6.gguf"]
        );
        assert_eq!(paths(&["*"]).unwrap().len(), 3);
        for wrong in [&[][..], &["*Q8*"], &["*Q4*", "model"], &[""]] {
            assert!(paths(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_complete_model_records_nothing() {
        let model = manifest(&["a", "b"]);
        let there = |paths: &[&str]| paths.iter().map(ToString::to_string).collect();
        assert_eq!(record(&model, &there(&["b"])), Some(vec!["b".into()]));
        assert_eq!(record(&model, &there(&["b", "a"])), None);
    }
}
