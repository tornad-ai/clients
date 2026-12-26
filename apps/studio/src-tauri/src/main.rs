//! tornad studio: browse catalogs, install models and keep sharing them from the tray.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use tauri::Manager;

mod commands;
mod daemon;
mod links;
mod publishing;
mod tray;
use tauri::Emitter;
use tauri_plugin_deep_link::DeepLinkExt;

/// Passed by the login item, so a start at login stays in the tray.
const HIDDEN: &str = "--hidden";

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,tornad=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let result = tauri::Builder::default()
        // A second launch shows the running window instead of competing for the home lock.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_main_window(app)
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN]),
        ))
        .setup(|app| {
            tray::setup(app)?;
            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    if let Some(link) = links::parse(url.as_str()) {
                        tray::show_main_window(&handle);
                        let _ = handle.emit("tornad://link", link);
                        break;
                    }
                }
            });
            app.manage(daemon::start(app.handle().clone())?);
            if !std::env::args().any(|a| a == HIDDEN) {
                tray::show_main_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            links::initial_link,
            links::release,
            links::open_discussion,
            publishing::open_invitation,
            publishing::publish_source,
            publishing::repository,
            publishing::connect,
            publishing::submit,
            commands::search,
            commands::info,
            commands::list_installed,
            commands::open_folder,
            commands::sources,
            commands::status,
            commands::install,
            commands::remove,
            commands::discard,
            commands::cancel,
            commands::seeders,
            commands::sync,
            commands::add_source,
            commands::enable_source,
            commands::prioritize_source,
            commands::set_sharing,
            commands::set_model_sharing,
        ])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|app, event| {
            // macOS: clicking the dock icon of a hidden window brings it back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = event
            {
                tray::show_main_window(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        }),
        Err(e) => {
            tracing::error!("tornad studio stopped: {e}");
            std::process::exit(1);
        }
    }
}
