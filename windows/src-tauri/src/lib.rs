mod autostart;
mod commands;
mod firewall;
mod host;
mod pc;
mod tray;
mod watched;

use commands::AppContext;
use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_window_state::StateFlags;

/// An event of the window can come before the setup below has finished.
fn report_page(app: &impl Manager<tauri::Wry>, visible: bool) {
    if let Some(context) = app.try_state::<AppContext>() {
        context.watch(|seen| seen.show(visible));
    }
}

pub fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.emit("window-visible", true);
        report_page(app, true);
    }
}

pub fn run() {
    let start_minimized = std::env::args().any(|arg| arg == "--minimized");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|arg| arg == "--minimized") {
                show_main_window(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                // The toolbar is the title bar. A state from before would bring the old one back.
                .with_state_flags(StateFlags::all() - StateFlags::VISIBLE - StateFlags::DECORATIONS)
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();
            let host = host::HostHandle::start(handle.clone());
            let context = AppContext::new(host.clone());
            app.manage(context);
            tray::setup(&handle, host.clone())?;
            pc::start_sampler(host);
            if !start_minimized {
                show_main_window(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } => api.prevent_close(),
                WindowEvent::Resized(_) if window.is_minimized().unwrap_or(false) => {}
                _ => return,
            }
            let _ = window.hide();
            let _ = window.emit("window-visible", false);
            report_page(window, false);
        })
        .invoke_handler(tauri::generate_handler![
            commands::dispatch_query,
            commands::save_annual,
            commands::resource_request,
            commands::startup_settings,
            commands::allow_connections,
            commands::watch_session,
            commands::host_state,
            commands::host_send,
            commands::host_readings,
            commands::usage_read,
            commands::export_requests,
            commands::cancel_export,
            commands::autostart_get,
            commands::autostart_set,
            commands::quit_app,
            commands::show_window,
            commands::cli_path,
        ])
        .run(tauri::generate_context!())
        .expect("error while running agentsDash");
}
