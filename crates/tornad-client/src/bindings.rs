//! Export the actual serialized client contracts; no handwritten frontend mirrors.
use std::{collections::BTreeMap, path::Path};
use ts_rs::TS;

/// Generate all frontend contracts and their dependencies into a directory.
pub fn export(directory: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let config = ts_rs::Config::new()
        .with_out_dir(directory)
        .with_large_int("number");
    crate::SearchHit::export_all(&config)?;
    crate::ModelDetail::export_all(&config)?;
    crate::Installed::export_all(&config)?;
    crate::Removed::export_all(&config)?;
    crate::SourceView::export_all(&config)?;
    crate::Event::export_all(&config)?;
    let mut names: Vec<_> = files(directory)?.into_keys().collect();
    names.sort();
    let index = names
        .iter()
        .filter(|name| name.as_str() != "index.ts")
        .map(|name| {
            let stem = name.trim_end_matches(".ts");
            format!("export type {{ {stem} }} from './{stem}';\n")
        })
        .collect::<String>();
    std::fs::write(directory.join("index.ts"), index)?;
    Ok(())
}
fn files(directory: &Path) -> Result<BTreeMap<String, Vec<u8>>, std::io::Error> {
    std::fs::read_dir(directory)?
        .map(|entry| {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            Ok((name, std::fs::read(entry.path())?))
        })
        .collect()
}
/// Fail on missing, modified, or extra generated files without rewriting the checkout.
pub fn check(directory: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    export(temp.path())?;
    if files(temp.path())? != files(directory)? {
        return Err(
            "TypeScript contracts are stale; run cargo run -p tornad-client --features ts --example export_types"
                .into(),
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn check_detects_edits_and_extra_files() {
        let temp = tempfile::tempdir().unwrap();
        super::export(temp.path()).unwrap();
        super::check(temp.path()).unwrap();
        std::fs::write(temp.path().join("SearchHit.ts"), "stale").unwrap();
        assert!(super::check(temp.path()).is_err());
        super::export(temp.path()).unwrap();
        std::fs::write(temp.path().join("Removed.ts"), "stale").unwrap();
        assert!(super::check(temp.path()).is_err());
    }
}
