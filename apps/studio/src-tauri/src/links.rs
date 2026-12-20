//! Desktop links select a trusted catalog entry or show a source invitation.
//! A link cannot specify a provider, a destination or any download options.
use crate::daemon::{Daemon, Request};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_deep_link::DeepLinkExt;
use tornad_client::{ContentId, Invitation, ModelDetail, OFFICIAL_SOURCE_KEY, Source};

#[derive(Serialize, Clone)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum Link {
    Model(ContentId),
    Source(Invitation),
}

pub fn parse(link: &str) -> Option<Link> {
    if let Some(id) = link.strip_prefix("tornad://model/") {
        return id.parse().ok().map(Link::Model);
    }
    tornad_client::parse_invite(link).ok().map(Link::Source)
}

#[tauri::command]
pub fn initial_link(app: AppHandle) -> Result<Option<Link>, String> {
    Ok(app
        .deep_link()
        .get_current()
        .map_err(|e| e.to_string())?
        .unwrap_or_default()
        .iter()
        .find_map(|url| parse(url.as_str())))
}

pub fn is_official(source: &Source) -> bool {
    source.enabled && source.public_key.to_string() == OFFICIAL_SOURCE_KEY
}

pub fn official(sources: Vec<Source>) -> Result<String, String> {
    sources
        .into_iter()
        .find(is_official)
        .map(|s| s.name)
        .ok_or_else(|| "The Tornad catalog is unavailable. Check your sources.".to_string())
}

#[tauri::command]
pub async fn release(daemon: State<'_, Daemon>, id: ContentId) -> Result<ModelDetail, String> {
    daemon.ask(|reply| Request::Release(id, reply)).await
}

fn discussion(name: &tornad_client::ModelName, id: ContentId) -> String {
    format!("{}/{name}?version={id}#discussion", crate::publishing::SITE)
}

#[tauri::command]
pub async fn open_discussion(daemon: State<'_, Daemon>, id: ContentId) -> Result<(), String> {
    let model = release(daemon, id).await?;
    open::that_detached(discussion(&model.entry.manifest.name, model.id))
        .map_err(|_| "Could not open the discussion".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tornad_client::official_source;

    #[test]
    fn only_exact_model_links_select_a_release() {
        let id = ContentId::of(b"release");
        let url = format!("tornad://model/{id}");
        assert!(matches!(parse(&url), Some(Link::Model(got)) if got == id));
        for value in [
            format!("{url}/"),
            format!("{url}?from=peer"),
            format!("{url}#save"),
            url.to_uppercase(),
            format!("tornad://model/{}", id.to_string().to_uppercase()),
            format!("tornad://model/{}", &id.to_string()[..63]),
            format!("tornad://user@model/{id}"),
            format!("https://model/{id}"),
            "tornad://model/team/name".into(),
            "file:///tmp/other".into(),
        ] {
            assert!(parse(&value).is_none());
        }
        let invite = format!("tornad://source/{OFFICIAL_SOURCE_KEY}?name=tornad");
        assert!(matches!(parse(&invite), Some(Link::Source(_))));
    }

    #[test]
    fn an_alias_cannot_override_the_trusted_key_or_local_preferences()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut renamed = official_source()?;
        let impostor = Source {
            public_key: ContentId::of(b"other"),
            ..renamed.clone()
        };
        renamed.name = "coast".into();
        assert_eq!(official(vec![impostor.clone(), renamed.clone()])?, "coast");
        renamed.enabled = false;
        assert!(official(vec![impostor, renamed]).is_err());
        assert!(official(vec![]).is_err());
        Ok(())
    }

    #[test]
    fn discussion_keeps_the_exact_version() -> Result<(), Box<dyn std::error::Error>> {
        let id = ContentId::of(b"v2");
        assert_eq!(
            discussion(&"Team/Model-v2".parse()?, id),
            format!("https://beta.tornad.ai/Team/Model-v2?version={id}#discussion")
        );
        Ok(())
    }
}
