//! Tray menu: the studio keeps sharing after its window closes, until Quit.
use crate::daemon::{Daemon, Request, Status};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    App, AppHandle, Manager, Window, WindowEvent,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
};
use tauri_plugin_autostart::ManagerExt;

const TRAY: &str = "main";
const STATUS_ITEM: &str = "status";

/// Build the tray icon and its menu.
pub fn setup(app: &App) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, STATUS_ITEM, "Starting…", false, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open tornad studio", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Resume sharing", false, None::<&str>)?;
    // A login item cannot preserve development flags or a temporary home.
    let login_available = !cfg!(debug_assertions)
        && std::env::var_os("TORNAD_HOME").is_none()
        && !std::env::args().any(|arg| arg == "--local-only");
    let login_on = login_available && app.autolaunch().is_enabled().unwrap_or(false);
    let login = CheckMenuItem::with_id(
        app,
        "login",
        "Start at login",
        login_available,
        login_on,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit tornad studio", true, None::<&str>)?;
    let first = PredefinedMenuItem::separator(app)?;
    let second = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[&status, &toggle, &first, &open, &login, &second, &quit],
    )?;
    let tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("tornad studio")
        // Linux reports no tray clicks, so the menu is the one control on every platform.
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => show_main_window(app),
            "toggle" => toggle_sharing(app),
            "login" if login_available => {
                let autolaunch = app.autolaunch();
                let result = match autolaunch.is_enabled() {
                    Ok(true) => autolaunch.disable(),
                    _ => autolaunch.enable(),
                };
                if let Err(e) = result {
                    tracing::warn!("could not change start at login: {e}");
                }
                let _ = login.set_checked(autolaunch.is_enabled().unwrap_or(false));
            }
            "quit" => app.exit(0),
            _ => {}
        });
    tray.icon(tauri::include_image!("icons/tray.png"))
        .icon_as_template(true)
        .build(app)?;
    app.manage(Items {
        status,
        toggle,
        sharing: AtomicBool::new(false),
    });
    Ok(())
}

struct Items {
    status: MenuItem<tauri::Wry>,
    toggle: MenuItem<tauri::Wry>,
    sharing: AtomicBool,
}

fn toggle_sharing(app: &AppHandle) {
    let Some(items) = app.try_state::<Items>() else {
        return;
    };
    let on = !items.sharing.load(Ordering::Relaxed);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(daemon) = handle.try_state::<Daemon>()
            && daemon
                .ask(|reply| Request::SetSharing(on, reply))
                .await
                .is_err()
        {
            tracing::warn!("Could not save sharing preference");
            show_main_window(&handle);
        }
    });
}

fn labels(status: &Status) -> (&'static str, &'static str) {
    let text = match status {
        Status { error: Some(_), .. } => "Library unavailable",
        Status {
            sharing: false,
            problems,
            ..
        } if !problems.is_empty() => "Sharing stopped",
        Status { sharing: false, .. } => "Sharing paused",
        Status {
            serving: Some(_),
            local_only: true,
            ..
        } => "Sharing locally",
        Status {
            serving: Some(_), ..
        } => "Sharing your models",
        _ => "Preparing to share…",
    };
    (
        text,
        if status.sharing {
            "Pause sharing"
        } else {
            "Resume sharing"
        },
    )
}

/// Both the tray and the window follow the daemon's confirmed state.
pub fn show_status(app: &AppHandle, status: &Status) {
    if let Some(items) = app.try_state::<Items>() {
        let (text, action) = labels(status);
        items.sharing.store(status.sharing, Ordering::Relaxed);
        let _ = items.status.set_text(text);
        let _ = items.toggle.set_text(action);
        let _ = items.toggle.set_enabled(status.error.is_none());
    }
}

/// Show, restore and focus the main window.
pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let result = window
            .show()
            .and_then(|()| window.unminimize())
            .and_then(|()| window.set_focus());
        if let Err(e) = result {
            tracing::warn!("could not show the window: {e}");
        }
    }
}

/// Closing the window hides it; sharing goes on from the tray.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event
        && window.label() == "main"
        && window.hide().is_ok()
    {
        api.prevent_close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_distinguishes_preparation_from_serving() {
        let mut status = Status::default();
        assert_eq!(labels(&status), ("Sharing paused", "Resume sharing"));
        status.problems = vec!["Sharing stopped: disk full".into()];
        assert_eq!(labels(&status), ("Sharing stopped", "Resume sharing"));
        status.sharing = true;
        assert_eq!(labels(&status), ("Preparing to share…", "Pause sharing"));
        status.serving = Some("test".into());
        assert_eq!(labels(&status).0, "Sharing your models");
        status.local_only = true;
        assert_eq!(labels(&status).0, "Sharing locally");
        status.error = Some("locked".into());
        assert_eq!(labels(&status).0, "Library unavailable");
    }
}
