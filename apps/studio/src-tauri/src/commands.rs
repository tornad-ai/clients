//! Window commands. Each one is a request to the daemon, which owns the client.
use crate::daemon::{Daemon, Request, Status};
use tauri::State;
use tornad_client::{Installed, ModelDetail, Removed, SearchHit, SourceView};

type Answer<T> = Result<T, String>;

#[tauri::command]
pub async fn search(
    daemon: State<'_, Daemon>,
    query: String,
    source: Option<String>,
) -> Answer<Vec<SearchHit>> {
    daemon.ask(|r| Request::Search(query, source, r)).await
}
#[tauri::command]
pub async fn info(daemon: State<'_, Daemon>, model: String) -> Answer<ModelDetail> {
    daemon.ask(|r| Request::Info(model, r)).await
}
#[tauri::command]
pub async fn list_installed(daemon: State<'_, Daemon>) -> Answer<Vec<Installed>> {
    daemon.ask(Request::Installed).await
}
#[derive(serde::Serialize)]
pub struct StudioSource {
    #[serde(flatten)]
    source: SourceView,
    official: bool,
}

#[tauri::command]
pub async fn sources(daemon: State<'_, Daemon>) -> Answer<Vec<StudioSource>> {
    Ok(daemon
        .ask(Request::Sources)
        .await?
        .into_iter()
        .map(|source| StudioSource {
            official: crate::links::is_official(&source),
            source,
        })
        .collect())
}
/// Live seeders per version, from the indexers of the enabled sources, or none when no
/// source counts them. Fetched here, not in the daemon, so a slow indexer never holds up
/// sharing or downloads.
#[tauri::command]
pub async fn seeders(
    daemon: State<'_, Daemon>,
) -> Answer<Option<std::collections::BTreeMap<String, u32>>> {
    let urls = daemon.ask(Request::SeederUrls).await?;
    if urls.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        tornad_client::seeder_counts(&urls)
            .await
            .into_iter()
            .map(|(version, n)| (version.to_string(), n))
            .collect(),
    ))
}
#[tauri::command]
pub async fn status(daemon: State<'_, Daemon>) -> Answer<Status> {
    daemon.ask(Request::Status).await
}
#[tauri::command]
pub async fn install(
    daemon: State<'_, Daemon>,
    model: String,
    files: Vec<String>,
    official: bool,
) -> Answer<Installed> {
    daemon
        .ask(|r| Request::Install(model, official, files, r))
        .await
}
#[tauri::command]
pub async fn discard(daemon: State<'_, Daemon>, id: tornad_client::ContentId) -> Answer<Removed> {
    daemon.ask(|r| Request::Discard(id, r)).await
}
#[tauri::command]
pub async fn remove(daemon: State<'_, Daemon>, model: String) -> Answer<Removed> {
    daemon.ask(|r| Request::Remove(model, r)).await
}
#[tauri::command]
pub async fn cancel(daemon: State<'_, Daemon>, model: String) -> Answer<()> {
    daemon.ask(|r| Request::Cancel(model, r)).await
}
#[tauri::command]
pub async fn sync(daemon: State<'_, Daemon>) -> Answer<()> {
    daemon.ask(Request::Sync).await
}
#[tauri::command]
pub async fn add_source(daemon: State<'_, Daemon>, name: String, key: String) -> Answer<()> {
    daemon.ask(|r| Request::AddSource(name, key, r)).await
}
#[tauri::command]
pub async fn enable_source(daemon: State<'_, Daemon>, name: String, enabled: bool) -> Answer<()> {
    daemon
        .ask(|r| Request::EnableSource(name, enabled, r))
        .await
}
#[tauri::command]
pub async fn prioritize_source(
    daemon: State<'_, Daemon>,
    name: String,
    priority: u32,
) -> Answer<()> {
    daemon
        .ask(|r| Request::PrioritizeSource(name, priority, r))
        .await
}
#[tauri::command]
pub async fn set_model_sharing(
    daemon: State<'_, Daemon>,
    id: tornad_client::ContentId,
    on: bool,
) -> Answer<()> {
    daemon.ask(|r| Request::SetModelSharing(id, on, r)).await
}
#[tauri::command]
pub async fn set_sharing(daemon: State<'_, Daemon>, on: bool) -> Answer<()> {
    daemon.ask(|r| Request::SetSharing(on, r)).await
}

/// The webview can request a registered model, never supply a path or URL to open.
#[tauri::command]
pub async fn open_folder(daemon: State<'_, Daemon>, id: String) -> Answer<()> {
    let path = daemon
        .ask(Request::Installed)
        .await?
        .into_iter()
        .find(|model| model.id.to_string() == id)
        .ok_or("Model is no longer installed")?
        .path;
    check_directory(&path)?;
    open::that_detached(path).map_err(|_| "Could not open the model folder".to_string())
}

fn check_directory(path: &std::path::Path) -> Answer<()> {
    if path.is_absolute() && path.is_dir() {
        Ok(())
    } else {
        Err("Model folder is unavailable".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_existing_absolute_directories_can_be_opened() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(check_directory(root).is_ok());
        assert!(check_directory(std::path::Path::new(".")).is_err());
        assert!(check_directory(&root.join("Cargo.toml")).is_err());
        assert!(check_directory(&root.join("missing-model-folder")).is_err());
    }
}
