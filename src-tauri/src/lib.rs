mod adapters;
mod capabilities;
mod commands;
mod credentials;
mod database;
mod models;
mod notifications;
mod oauth;
mod refresh;
mod scheduler;
mod state;

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, WindowEvent,
};

use adapters::AdapterRegistry;
use database::Database;
use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let adapters = AdapterRegistry::new().expect("provider HTTP client initialization failed");
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .setup(move |app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| format!("application data directory is unavailable: {error}"))?;
            let db = Database::open(&data_dir.join("usage-monitor.sqlite3"))?;
            let state = AppState::new(db, adapters.clone(), app.handle().clone());
            app.manage(state.clone());
            setup_tray(app)?;
            if std::env::args().any(|argument| argument == "--minimized") {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            scheduler::start(app.handle().clone(), state);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_monitors,
            commands::list_connections,
            commands::list_capabilities,
            commands::oauth_capabilities,
            commands::begin_delegated_cli_oauth,
            commands::inspect_delegated_cli_oauth,
            commands::cancel_delegated_cli_oauth,
            commands::begin_oauth_authorization,
            commands::inspect_oauth_authorization,
            commands::cancel_oauth_authorization,
            commands::finalize_oauth_authorization,
            commands::delete_connection,
            commands::switch_monitor_connection,
            commands::list_history,
            commands::list_history_page,
            commands::updater_available,
            commands::clear_history,
            commands::refresh_monitor,
            commands::refresh_all,
            commands::set_monitor_auto_refresh,
            commands::set_monitor_alert_rule,
            commands::set_monitor_archived,
            commands::delete_monitor,
            commands::create_monitor,
            commands::reauthorize_monitor,
            commands::detect_credentials,
            commands::export_backup,
            commands::export_diagnostics,
            commands::import_backup,
            commands::get_settings,
            commands::save_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AI Usage Monitor");
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show AI Usage Monitor", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip("AI Usage Monitor")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
