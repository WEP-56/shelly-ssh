use serde::Deserialize;
use tauri::{
    menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Emitter, Manager,
};

const TRAY_ID: &str = "shelly-tray";
const OPEN_ID: &str = "tray-open";
const CONNECTION_PREFIX: &str = "tray-connection:";
const EXIT_ID: &str = "tray-exit";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayConnection {
    id: String,
    name: String,
    host: String,
    username: String,
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn tray_menu(
    app: &AppHandle,
    connections: &[TrayConnection],
    language: &str,
) -> tauri::Result<Menu<tauri::Wry>> {
    let chinese = language == "zh-CN";
    let open = MenuItem::with_id(
        app,
        OPEN_ID,
        if chinese {
            "打开窗口"
        } else {
            "Open window"
        },
        true,
        None::<&str>,
    )?;

    let connection_items = connections
        .iter()
        .map(|connection| {
            let label = if connection.name.trim().is_empty() {
                format!("{}@{}", connection.username, connection.host)
            } else {
                format!(
                    "{}  ({}@{})",
                    connection.name, connection.username, connection.host
                )
            };
            MenuItem::with_id(
                app,
                format!("{CONNECTION_PREFIX}{}", connection.id),
                label,
                true,
                None::<&str>,
            )
        })
        .collect::<tauri::Result<Vec<_>>>()?;

    let empty;
    let connection_refs: Vec<&dyn IsMenuItem<tauri::Wry>> = if connection_items.is_empty() {
        empty = MenuItem::with_id(
            app,
            "tray-no-connections",
            if chinese {
                "暂无已连接会话"
            } else {
                "No connected sessions"
            },
            false,
            None::<&str>,
        )?;
        vec![&empty]
    } else {
        connection_items
            .iter()
            .map(|item| item as &dyn IsMenuItem<tauri::Wry>)
            .collect()
    };
    let connections_menu = Submenu::with_id_and_items(
        app,
        "tray-connections",
        if chinese {
            "直接跳转连接"
        } else {
            "Jump to connection"
        },
        true,
        &connection_refs,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let exit = MenuItem::with_id(
        app,
        EXIT_ID,
        if chinese {
            "退出 Shelly"
        } else {
            "Exit Shelly"
        },
        true,
        None::<&str>,
    )?;

    Menu::with_items(app, &[&open, &connections_menu, &separator, &exit])
}

pub fn init(app: &mut App) -> tauri::Result<()> {
    let menu = tray_menu(app.handle(), &[], "en")?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| tauri::Error::AssetNotFound("default window icon".into()))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("Shelly")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            if id == OPEN_ID {
                show_main_window(app);
            } else if id == EXIT_ID {
                app.exit(0);
            } else if let Some(connection_id) = id.strip_prefix(CONNECTION_PREFIX) {
                show_main_window(app);
                let _ = app.emit("tray-open-connection", connection_id.to_owned());
            }
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[tauri::command]
pub fn tray_update_connections(
    app: AppHandle,
    connections: Vec<TrayConnection>,
    language: String,
) -> Result<(), String> {
    let menu = tray_menu(&app, &connections, &language).map_err(|err| err.to_string())?;
    let tray = app
        .tray_by_id(TRAY_ID)
        .ok_or_else(|| "Shelly tray icon is unavailable".to_owned())?;
    tray.set_menu(Some(menu)).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn app_exit(app: AppHandle) {
    app.exit(0);
}
