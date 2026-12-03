use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

#[cfg(target_os = "linux")]
mod linux_tray;

#[derive(Default)]
struct DevMode(AtomicBool);

#[tauri::command]
fn get_dev_mode(dev_mode: tauri::State<'_, DevMode>) -> bool {
    dev_mode.0.load(Ordering::Relaxed)
}

#[tauri::command]
fn set_tray_countdown(app: tauri::AppHandle, phase: String, time: String) -> Result<(), String> {
    #[cfg(desktop)]
    let countdown = format!("{phase} · {time}");
    #[cfg(target_os = "linux")]
    linux_tray::set_countdown(&app, time, countdown);
    #[cfg(all(desktop, not(target_os = "linux")))]
    if let Some(item) = app.try_state::<tauri::menu::MenuItem<tauri::Wry>>() {
        item.set_text(&countdown)
            .map_err(|error| error.to_string())?;
        if let Some(tray) = app.tray_by_id("pomodoro") {
            tray.set_tooltip(Some(&countdown))
                .map_err(|error| error.to_string())?;
            #[cfg(target_os = "macos")]
            tray.set_title(Some(&time))
                .map_err(|error| error.to_string())?;
        }
    }
    #[cfg(not(desktop))]
    let _ = (app, phase, time);
    Ok(())
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg(desktop)]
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

#[cfg(all(desktop, not(target_os = "linux")))]
fn show_timer(app: &tauri::AppHandle) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;
    window.show()?;
    window.unminimize()?;
    window.set_focus()
}

#[cfg(all(desktop, not(target_os = "linux")))]
fn install_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::{
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
        tray::TrayIconBuilder,
    };

    let countdown = MenuItem::with_id(app, "tray.countdown", "Pomodoro", false, None::<&str>)?;
    let timer = MenuItem::with_id(app, "tray.show-timer", "Show Timer", true, None::<&str>)?;
    let preferences =
        MenuItem::with_id(app, "tray.preferences", "Preferences", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "tray.quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&countdown, &timer, &preferences, &separator, &quit])?;
    let icon = app.default_window_icon().ok_or_else(|| {
        tauri::Error::InvalidIcon(std::io::Error::other("missing Pomodoro window icon"))
    })?;

    TrayIconBuilder::with_id("pomodoro")
        .icon(icon.clone())
        .tooltip("Pomodoro")
        .menu(&menu)
        .on_menu_event(|app, event: MenuEvent| {
            match event.id().as_ref() {
                "tray.show-timer" => {
                    if let Err(error) = show_timer(app) {
                        eprintln!("Failed to show the timer: {error}");
                    }
                }
                "tray.preferences" => {
                    let app = app.clone();
                    let open = move || {
                        if let Err(error) = open_preferences(&app) {
                            eprintln!("Failed to open Preferences: {error}");
                        }
                    };
                    // WebView2 window creation cannot block the native menu callback.
                    #[cfg(target_os = "windows")]
                    tauri::async_runtime::spawn_blocking(open);
                    #[cfg(not(target_os = "windows"))]
                    open();
                }
                "tray.quit" => app.exit(0),
                _ => {}
            }
        })
        .build(app)?;
    app.manage(countdown);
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
        .invoke_handler(tauri::generate_handler![
            greet,
            get_dev_mode,
            set_tray_countdown
        ])
        .setup(|app| {
            let window = app
                .get_webview_window("main")
                .ok_or(tauri::Error::WindowNotFound)?;
            #[cfg(target_os = "linux")]
            install_titlebar(&window)?;
            #[cfg(target_os = "linux")]
            use linux_tray::install_tray;
            #[cfg(desktop)]
            if let Err(error) = install_tray(app) {
                eprintln!("Failed to create the system tray icon: {error}");
            }
            window.show()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
