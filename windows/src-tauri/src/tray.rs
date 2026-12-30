use crate::{commands::AppContext, host::HostHandle};
use serde_json::Value;
use tauri::{
    AppHandle, Emitter, Manager,
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const TRAY_ID: &str = "agentsdash-tray";
const TRAY_PNG: &[u8] = include_bytes!("../icons/tray.png");

fn needs_label(count: u64) -> String {
    if count == 1 {
        "1 session needs you".into()
    } else {
        format!("{count} sessions need you")
    }
}

fn attention_items(state: &Value) -> Vec<String> {
    state["attentionByComputer"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let count = row["count"].as_u64()?;
            let name = row["name"].as_str()?.replace('&', "&&");
            (count > 0).then(|| format!("{count} on {name}"))
        })
        .collect()
}

fn collection_title(state: &Value) -> String {
    if state["ending"].as_bool() == Some(true) {
        return if state["evaluating"].as_bool() == Some(true) {
            "Finishing a paid request…".into()
        } else {
            "Quitting…".into()
        };
    }
    match state["collection"]["state"].as_str().unwrap_or("starting") {
        "running" => "Collector running".into(),
        "delayed" => "Collector heartbeat delayed".into(),
        "stopping" => "Stopping collector…".into(),
        "paused" => "Collector stopped".into(),
        "failed" => "Collector stopped by an error".into(),
        _ => "Starting collector…".into(),
    }
}

fn build_menu(app: &AppHandle, state: Option<&Value>) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    let title = state
        .map(collection_title)
        .unwrap_or_else(|| "Starting collector…".into());
    let status_item = MenuItem::with_id(app, "status", &title, false, None::<&str>)?;
    menu.append(&status_item)?;

    let gateway_listening = state
        .and_then(|s| s.pointer("/gateway/state"))
        .and_then(Value::as_str)
        == Some("Listening");
    if gateway_listening {
        let gw = MenuItem::with_id(app, "gw", "Gateway listening", false, None::<&str>)?;
        menu.append(&gw)?;
    }

    if let Some(issue) = state
        .and_then(|s| s.pointer("/collection/issue"))
        .and_then(Value::as_str)
    {
        let item = MenuItem::with_id(app, "issue", issue, false, None::<&str>)?;
        menu.append(&item)?;
    }

    menu.append(&PredefinedMenuItem::separator(app)?)?;

    if state.and_then(|s| s["ending"].as_bool()) == Some(true) {
        let quit_now = MenuItem::with_id(app, "quit-now", "Quit now", true, None::<&str>)?;
        menu.append(&quit_now)?;
        return Ok(menu);
    }

    let open = MenuItem::with_id(app, "open", "Open agentsDash", true, None::<&str>)?;
    menu.append(&open)?;

    let approvals = state
        .and_then(|s| s.pointer("/gateway/pending"))
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    if approvals > 0 {
        let label = format!(
            "Review {approvals} approval{}…",
            if approvals == 1 { "" } else { "s" }
        );
        let item = MenuItem::with_id(app, "approvals", &label, true, None::<&str>)?;
        menu.append(&item)?;
    }

    let needs = state.and_then(|s| s["attention"].as_u64()).unwrap_or(0);
    if needs > 0 {
        let label = format!("{}…", needs_label(needs));
        let item = MenuItem::with_id(app, "monitor", &label, true, None::<&str>)?;
        menu.append(&item)?;
        for (index, text) in state.into_iter().flat_map(attention_items).enumerate() {
            let id = format!("monitor-{index}");
            let item = MenuItem::with_id(app, id, text, true, None::<&str>)?;
            menu.append(&item)?;
        }
    }

    menu.append(&PredefinedMenuItem::separator(app)?)?;

    let phase = state
        .and_then(|s| s.pointer("/collection/state"))
        .and_then(Value::as_str)
        .unwrap_or("starting");
    let active = matches!(phase, "running" | "delayed" | "stopping");
    let changing = matches!(phase, "starting" | "stopping");
    if active {
        let stop = MenuItem::with_id(app, "pause", "Stop collector", !changing, None::<&str>)?;
        menu.append(&stop)?;
    } else {
        let start = MenuItem::with_id(app, "resume", "Start collector", !changing, None::<&str>)?;
        menu.append(&start)?;
    }

    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let quit = MenuItem::with_id(app, "quit", "Quit agentsDash", true, None::<&str>)?;
    menu.append(&quit)?;
    Ok(menu)
}

pub fn setup(app: &AppHandle, host: HostHandle) -> tauri::Result<()> {
    let icon = Image::from_bytes(TRAY_PNG)?;
    let menu = build_menu(app, None)?;
    let host_menu = host.clone();
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("agentsDash · Starting collector…")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => crate::show_main_window(app),
            "approvals" => {
                crate::show_main_window(app);
                let _ = app.emit("navigate-action", "approvals");
            }
            id if id == "monitor" || id.starts_with("monitor-") => {
                crate::show_main_window(app);
                let _ = app.emit("navigate-action", "monitor");
            }
            "pause" => host_menu.fire("pause", serde_json::json!({})),
            "resume" => host_menu.fire("resume", serde_json::json!({})),
            "quit" => {
                if host_menu.is_gateway_listening() || app.state::<AppContext>().is_exporting() {
                    crate::show_main_window(app);
                    let _ = app.emit("confirm-quit", ());
                } else {
                    host_menu.fire("quit", serde_json::json!({ "now": false }));
                }
            }
            "quit-now" => host_menu.fire("quit", serde_json::json!({ "now": true })),
            _ => (),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

pub fn update(app: &AppHandle, state: &Value) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let title = collection_title(state);
    let approvals = state
        .pointer("/gateway/pending")
        .and_then(Value::as_array)
        .map(|a| a.len() as u64)
        .unwrap_or(0);
    let needs = state["attention"].as_u64().unwrap_or(0);
    let waiting = approvals + needs;
    let tooltip = if waiting > 0 {
        format!("agentsDash ({waiting}) · {title}")
    } else {
        format!("agentsDash · {title}")
    };
    let _ = tray.set_tooltip(Some(&tooltip));
    if let Ok(menu) = build_menu(app, Some(state)) {
        let _ = tray.set_menu(Some(menu));
    }
    let _ = app.get_webview_window("main");
}
