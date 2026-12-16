//! System tray menu and instant show/focus toggle for standby mode.

use std::sync::atomic::Ordering;

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

pub fn show_and_focus_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn handle_tray_menu_event(
    app_handle: &AppHandle,
    event_id: &str,
    warm_handle: &CheckMenuItem<tauri::Wry>,
) {
    match event_id {
        "tray_open" => show_and_focus_main(app_handle),
        "tray_pick" => {
            show_and_focus_main(app_handle);
            let _ = app_handle.emit("request-open-dialog", ());
        }
        "tray_warm" => {
            let state = app_handle.state::<AppState>();
            let next = !state.keep_warm_in_tray.load(Ordering::Relaxed);
            state.keep_warm_in_tray.store(next, Ordering::Relaxed);
            let _ = warm_handle.set_checked(next);
            let _ = app_handle.emit("tray-warm-changed", next);
        }
        "tray_quit" => {
            let state = app_handle.state::<AppState>();
            let has_dirty = state.actor.has_any_dirty_doc().unwrap_or(false);
            if has_dirty && app_handle.get_webview_window("main").is_some() {
                show_and_focus_main(app_handle);
                let _ = app_handle.emit("tray-request-quit", ());
            } else {
                state.explicit_quit.store(true, Ordering::Relaxed);
                app_handle.exit(0);
            }
        }
        _ => {}
    }
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "tray_open", "Mở ZunPDF", true, None::<&str>)?;
    let pick_item = MenuItem::with_id(app, "tray_pick", "Mở tệp PDF...", true, None::<&str>)?;
    let warm_initial = app
        .state::<AppState>()
        .keep_warm_in_tray
        .load(Ordering::Relaxed);
    let warm_item = CheckMenuItem::with_id(
        app,
        "tray_warm",
        "Giữ mở nhanh ở khay hệ thống",
        true,
        warm_initial,
        None::<&str>,
    )?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "tray_quit", "Thoát hoàn toàn", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open_item, &pick_item, &warm_item, &sep, &quit_item])?;

    let warm_handle = warm_item.clone();
    if let Ok(mut slot) = app.state::<AppState>().tray_warm_item.lock() {
        *slot = Some(warm_item.clone());
    }
    let icon = Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

    TrayIconBuilder::with_id("zunpdf-tray")
        .icon(icon)
        .tooltip("ZunPDF — Đang sẵn sàng mở PDF tức thì")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| {
            handle_tray_menu_event(app_handle, event.id.as_ref(), &warm_handle);
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_and_focus_main(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}
