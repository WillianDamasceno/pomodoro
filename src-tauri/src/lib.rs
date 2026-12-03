use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

#[derive(Default)]
struct DevMode(AtomicBool);

#[tauri::command]
fn get_dev_mode(dev_mode: tauri::State<'_, DevMode>) -> bool {
    dev_mode.0.load(Ordering::Relaxed)
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg(target_os = "linux")]
fn open_preferences(app: &tauri::AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("preferences") {
        window.unminimize()?;
        return window.set_focus();
    }

    let main_window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;
    tauri::WebviewWindowBuilder::new(
        app,
        "preferences",
        tauri::WebviewUrl::App("index.html?view=preferences".into()),
    )
    .parent(&main_window)?
    .title("Preferences")
    .inner_size(420.0, 300.0)
    .build()?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_titlebar(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use gtk::{atk::prelude::AtkObjectExt, prelude::*};
    use tauri::Emitter;

    let native_window = window.gtk_window()?;
    let titlebar = gtk::HeaderBar::new();
    titlebar.set_title(native_window.title().as_deref());
    titlebar.set_show_close_button(true);

    let menu = gtk::Menu::new();
    let preferences = gtk::MenuItem::with_label("Preferences");
    let app = window.app_handle().clone();
    preferences.connect_activate(move |_| {
        if let Err(error) = open_preferences(&app) {
            eprintln!("Failed to open Preferences: {error}");
        }
    });
    menu.append(&preferences);
    menu.append(&gtk::SeparatorMenuItem::new());

    let dev_mode = gtk::CheckMenuItem::with_label("Dev Mode");
    let app = window.app_handle().clone();
    let target = tauri::EventTarget::webview_window(window.label());
    dev_mode.connect_toggled(move |item| {
        let enabled = item.is_active();
        app.state::<DevMode>().0.store(enabled, Ordering::Relaxed);
        if let Err(error) = app.emit_to(target.clone(), "dev-mode-changed", enabled) {
            eprintln!("Failed to send Dev Mode change: {error}");
        }
    });
    menu.append(&dev_mode);
    menu.show_all();

    let menu_button = gtk::MenuButton::new();
    let icon = gtk::Image::from_icon_name(Some("open-menu-symbolic"), gtk::IconSize::Button);
    menu_button.set_popup(Some(&menu));
    menu_button.set_image(Some(&icon));
    menu_button.set_always_show_image(true);
    menu_button.set_relief(gtk::ReliefStyle::None);
    menu_button.set_tooltip_text(Some("Application menu"));
    if let Some(accessible) = menu_button.accessible() {
        accessible.set_name("Application menu");
    }

    titlebar.pack_end(&menu_button);
    native_window.set_titlebar(Some(&titlebar));
    titlebar.show_all();
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(DevMode::default())
        .invoke_handler(tauri::generate_handler![greet, get_dev_mode])
        .setup(|app| {
            let window = app
                .get_webview_window("main")
                .ok_or(tauri::Error::WindowNotFound)?;
            #[cfg(target_os = "linux")]
            install_titlebar(&window)?;
            window.show()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
