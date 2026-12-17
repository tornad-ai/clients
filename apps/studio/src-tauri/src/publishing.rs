//! Never put signing keys, device secrets or access tokens on the window event bus.
use crate::daemon::{Daemon, Request};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_deep_link::DeepLinkExt;
use tornad_client::{Client, Error, Invitation, Published};

const SITE: &str = "https://beta.tornad.ai";
#[derive(Serialize)]
pub struct Repository {
    invitation: Invitation,
    managed: bool,
    account: Option<String>,
    releases: Vec<Release>,
}
#[derive(Serialize)]
struct Release {
    name: String,
    id: String,
    version: String,
}

pub fn repository_info(client: &Client, name: &str) -> Result<Repository, Error> {
    let invitation = client.invitation(name)?;
    let managed = client.publisher_key(name, false).is_ok();
    let account = client
        .credentials()?
        .filter(|c| c.site == SITE)
        .map(|c| c.namespace);
    let releases = client
        .search("", Some(name))?
        .into_iter()
        .map(|hit| Release {
            name: hit.entry.manifest.name.to_string(),
            id: hit.id.to_string(),
            version: hit.entry.manifest.version,
        })
        .collect();
    Ok(Repository {
        invitation,
        managed,
        account,
        releases,
    })
}

pub async fn login(client: &Client, app: &AppHandle) -> Result<String, Error> {
    let signed = client
        .login(SITE, "Tornad Studio", |code| {
            let _ = app.emit("tornad://verification", &code.user_code);
            let url = format!("{SITE}/device?code={}", code.user_code);
            if code
                .user_code
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            {
                let _ = open::that_detached(url);
            }
        })
        .await?;
    Ok(signed.namespace)
}

pub async fn send(client: &Client, name: &str, id: &str) -> Result<Published, Error> {
    if client.credentials()?.is_none_or(|c| c.site != SITE) {
        return Err(Error::Invalid("connect to beta.tornad.ai first".into()));
    }
    let id: tornad_client::ContentId = id.parse()?;
    client
        .submit_release(
            name,
            &format!("tornad:{id}"),
            &client.publisher_key(name, false)?,
        )
        .await
}

#[tauri::command]
pub fn open_invitation(app: AppHandle, link: Option<String>) -> Result<Option<Invitation>, String> {
    let Some(link) = link else {
        let urls = app
            .deep_link()
            .get_current()
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        return Ok(urls
            .into_iter()
            .find_map(|url| tornad_client::parse_invite(url.as_str()).ok()));
    };
    tornad_client::parse_invite(&link)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn repository(daemon: State<'_, Daemon>, name: String) -> Result<Repository, String> {
    daemon.ask(|r| Request::Repository(name, r)).await
}

#[tauri::command]
pub async fn publish_source(
    daemon: State<'_, Daemon>,
    name: String,
    license: String,
) -> Result<Option<Repository>, String> {
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title("Choose a folder containing one directory per model")
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    let root = folder.path().to_path_buf();
    let confirm=rfd::AsyncMessageDialog::new().set_title("Publish this folder?")
        .set_description(format!("Replace the complete {name} catalog with all model subfolders in {}? Check that every file is public. Files will be available from this computer while sharing is on.",root.display()))
        .set_buttons(rfd::MessageButtons::OkCancel).show().await;
    if confirm != rfd::MessageDialogResult::Ok {
        return Ok(None);
    }
    daemon
        .ask(|r| Request::Publish(name, root, license, r))
        .await
        .map(Some)
}

#[tauri::command]
pub async fn connect(daemon: State<'_, Daemon>) -> Result<String, String> {
    daemon.ask(Request::Connect).await
}

#[tauri::command]
pub async fn submit(
    daemon: State<'_, Daemon>,
    name: String,
    id: String,
) -> Result<Published, String> {
    daemon.ask(|r| Request::Submit(name, id, r)).await
}
