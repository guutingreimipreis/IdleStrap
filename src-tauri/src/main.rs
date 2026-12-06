#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod fastflags;
mod fps;
mod login;
mod model;
mod native;
mod optimizer;
mod roblox;
mod sessions;
mod updates;
mod webhook;

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Abrir IdleStrap", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Sair do IdleStrap", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("idlestrap")
        .tooltip("IdleStrap")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "quit" => {
                let shared = app.state::<sessions::Shared>();
                commands::save_checkpoint(shared.inner());
                shared.0.runtime.lock().unwrap().restore_optimizations();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments
        .next()
        .is_some_and(|arg| arg == "--capture-window")
    {
        let pid = arguments.next().and_then(|arg| arg.to_str()?.parse().ok());
        let window = arguments.next().and_then(|arg| arg.to_str()?.parse().ok());
        native::capture_worker(pid, window);
        return;
    }
    if native::shift_held() || std::env::args().any(|arg| arg == "--safe-video") {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "--disable-gpu --disable-gpu-compositing",
        );
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::AvailableUpdate::default())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main(app)
        }))
        .setup(|app| {
            let legacy_guard = native::NamedObjects::acquire(&["Local\\IdleStrap.Desktop"], true)
                .map_err(std::io::Error::other)?;
            app.manage(legacy_guard);
            let path = if let Some(test_home) =
                std::env::var_os("IDLESTRAP_DATA_DIR").filter(|path| !path.is_empty())
            {
                std::path::PathBuf::from(test_home)
            } else {
                app.path().app_local_data_dir()?
            };
            let store = model::Store::open_recovering(path.join("vault.dpapi"));
            let state = sessions::Shared::new(store);
            commands::restore_multi(&state);
            sessions::watch(state.clone());
            app.manage(state);
            app.manage(login::Login::default());
            setup_tray(app)?;
            let handle = app.handle().clone();
            native::overlay_hotkey(move || {
                let handle = handle.clone();
                let dispatcher = handle.clone();
                let _ = dispatcher.run_on_main_thread(move || {
                    if let Some(overlay) = handle.get_webview_window("overlay") {
                        if overlay.is_visible().unwrap_or(false) {
                            let _ = overlay.hide();
                        } else {
                            let state = handle.state::<sessions::Shared>();
                            if state
                                .inner()
                                .0
                                .store
                                .lock()
                                .unwrap()
                                .ensure_available()
                                .is_ok()
                            {
                                let _ = overlay.show();
                            }
                        }
                    }
                });
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if matches!(window.label(), "main" | "overlay") {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            updates::check_for_update,
            updates::install_update,
            commands::snapshot,
            commands::add_account,
            commands::account_photos,
            commands::edit_account,
            commands::save_alt_optimization,
            fastflags::export_alt_fastflags,
            fastflags::read_potato_mode,
            fastflags::save_potato_mode,
            fps::read_fps,
            fps::save_fps,
            optimizer::clean_old_roblox_logs,
            commands::remove_accounts,
            commands::verify_account,
            login::start_login,
            login::cancel_login,
            commands::save_settings,
            commands::set_multi,
            commands::save_appearance,
            commands::save_workspace,
            commands::game_catalog,
            commands::game_details,
            commands::account_presence,
            webhook::save_webhook,
            webhook::test_webhook,
            commands::close_all_roblox,
            commands::toggle_afk,
            commands::launch,
            commands::open_frontpage,
            commands::save_preset,
            commands::remove_preset,
            commands::cancel_queue,
            commands::find_servers,
            commands::follow_target,
            commands::friends,
            commands::save_favorite,
            commands::remove_favorite,
            commands::window_action,
            commands::grid,
            commands::capture,
            commands::preview_windows,
            commands::preview_frame,
            commands::devices,
            commands::open_overlay,
            commands::backup,
            commands::restore,
            commands::open_data,
        ])
        .run(tauri::generate_context!());
    if let Err(error) = app {
        eprintln!("IdleStrap: {error}");
    }
}
