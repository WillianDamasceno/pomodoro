use tauri::Manager;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg(target_os = "linux")]
fn install_titlebar(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use gtk::{atk::prelude::AtkObjectExt, prelude::*};

    let native_window = window.gtk_window()?;
    let titlebar = gtk::HeaderBar::new();
    titlebar.set_title(native_window.title().as_deref());
    titlebar.set_show_close_button(true);

    let menu = gtk::Menu::new();
    menu.append(&gtk::CheckMenuItem::with_label("Dev Mode"));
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
        .invoke_handler(tauri::generate_handler![greet])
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
