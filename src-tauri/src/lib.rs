use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

#[cfg(target_os = "linux")]
mod linux_tray;
mod timer_preferences;

#[derive(Default)]
struct DevMode(AtomicBool);

#[derive(Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
enum TrayTimerAction {
    Start,
    Pause,
    Resume,
    Reset,
    Skip,
}

#[cfg(desktop)]
impl TrayTimerAction {
    const ALL: [Self; 5] = [
        Self::Start,
        Self::Pause,
        Self::Resume,
        Self::Reset,
        Self::Skip,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::Reset => "Reset",
            Self::Skip => "Skip",
        }
    }

    fn is_enabled(self, primary_action: Self) -> bool {
        match self {
            Self::Reset => primary_action != Self::Start,
            Self::Skip => true,
            _ => self == primary_action,
        }
    }

    fn is_visible(self, primary_action: Self) -> bool {
        matches!(self, Self::Reset | Self::Skip) || self == primary_action
    }

    fn emit(self, app: &tauri::AppHandle) -> tauri::Result<()> {
        use tauri::Emitter;
        app.emit_to(
            tauri::EventTarget::webview_window("main"),
            "tray-timer-action",
            self,
        )
    }
}

#[tauri::command]
fn get_dev_mode(dev_mode: tauri::State<'_, DevMode>) -> bool {
    dev_mode.0.load(Ordering::Relaxed)
}

#[tauri::command]
async fn confirm_timer_completion(
    window: tauri::WebviewWindow,
    message: String,
) -> Result<bool, String> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

    #[cfg(desktop)]
    let show_on_completion = timer_preferences::load_preferences(window.app_handle().clone())
        .ok()
        .flatten()
        .is_none_or(|preferences| preferences.show_timer_on_completion);

    let (response, mut result) = tauri::async_runtime::channel(1);
    let dialog_window = window.clone();
    window
        .run_on_main_thread(move || {
            #[cfg(desktop)]
            if show_on_completion {
                let app = dialog_window.app_handle();
                #[cfg(target_os = "linux")]
                let restored = linux_tray::show_timer(app, None);
                #[cfg(not(target_os = "linux"))]
                let restored = show_timer(app);
                if let Err(error) = restored {
                    eprintln!("Failed to show the timer window on completion: {error}");
                }
            }

            let dialog = dialog_window
                .dialog()
                .message(message)
                .title("Timer complete")
                .buttons(MessageDialogButtons::Ok);
            #[cfg(desktop)]
            let dialog = dialog.parent(&dialog_window);
            dialog.show(move |confirmed| {
                let _ = response.try_send(confirmed);
            });
        })
        .map_err(|error| error.to_string())?;
    result
        .recv()
        .await
        .ok_or_else(|| "No response from the timer completion dialog".into())
}

#[tauri::command]
fn set_tray_countdown(
    app: tauri::AppHandle,
    time: String,
    primary_action: TrayTimerAction,
    controls_enabled: bool,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    linux_tray::set_countdown(&app, time, primary_action, controls_enabled);
    #[cfg(all(desktop, not(target_os = "linux")))]
    if let Some(tray) = app.tray_by_id("pomodoro") {
        tray.set_tooltip(Some(format!("Pomodoro · {time}")))
            .map_err(|error| error.to_string())?;
        #[cfg(target_os = "macos")]
        tray.set_title(Some(&time))
            .map_err(|error| error.to_string())?;
    }
    #[cfg(all(desktop, not(target_os = "linux")))]
    if let Some(items) = app.try_state::<TrayTimerItems>() {
        items
            .update(primary_action, controls_enabled)
            .map_err(|error| error.to_string())?;
    }
    #[cfg(not(desktop))]
    let _ = (app, time, primary_action, controls_enabled);
    Ok(())
}

#[cfg(all(desktop, not(target_os = "linux")))]
struct TrayTimerItems {
    menu: tauri::menu::Menu<tauri::Wry>,
    controls: Vec<(TrayTimerAction, tauri::menu::MenuItem<tauri::Wry>)>,
}

#[cfg(all(desktop, not(target_os = "linux")))]
impl TrayTimerItems {
    fn update(&self, primary_action: TrayTimerAction, controls_enabled: bool) -> tauri::Result<()> {
        let mut position = 0;
        for (action, item) in &self.controls {
            let present = self.menu.get::<str>(item.id().as_ref()).is_some();
            if action.is_visible(primary_action) {
                item.set_enabled(controls_enabled && action.is_enabled(primary_action))?;
                if !present {
                    self.menu.insert(item, position)?;
                }
                position += 1;
            } else if present {
                self.menu.remove(item)?;
            }
        }
        Ok(())
    }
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
    .inner_size(420.0, 370.0)
    .build()?;
    Ok(())
}

#[cfg(desktop)]
fn close_timer_to_tray(window: &tauri::Window, event: &tauri::WindowEvent) {
    let tauri::WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    if window.label() != "main" {
        return;
    }

    let app = window.app_handle();
    #[cfg(target_os = "linux")]
    let tray_available = linux_tray::is_available(app);
    #[cfg(not(target_os = "linux"))]
    let tray_available = app.tray_by_id("pomodoro").is_some();
    if tray_available
        && timer_preferences::load_preferences(app.clone())
            .ok()
            .flatten()
            .is_some_and(|preferences| preferences.keep_running_in_background)
    {
        match window.hide() {
            Ok(()) => api.prevent_close(),
            Err(error) => eprintln!("Failed to hide the timer window: {error}"),
        }
    }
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
        menu::{IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
        tray::TrayIconBuilder,
    };

    let controls = TrayTimerAction::ALL
        .into_iter()
        .map(|action| {
            let item = MenuItem::with_id(
                app,
                format!("tray.timer.{}", action.label()),
                action.label(),
                false,
                None::<&str>,
            )?;
            Ok((action, item))
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let controls_separator = PredefinedMenuItem::separator(app)?;
    let timer = MenuItem::with_id(app, "tray.show-timer", "Show Timer", true, None::<&str>)?;
    let preferences =
        MenuItem::with_id(app, "tray.preferences", "Preferences", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "tray.quit", "Quit", true, None::<&str>)?;
    let mut items: Vec<&dyn IsMenuItem<tauri::Wry>> = controls
        .iter()
        .filter(|(action, _)| action.is_visible(TrayTimerAction::Start))
        .map(|(_, item)| item as &dyn IsMenuItem<tauri::Wry>)
        .collect();
    items.extend([
        &controls_separator as &dyn IsMenuItem<tauri::Wry>,
        &timer,
        &preferences,
        &separator,
        &quit,
    ]);
    let menu = Menu::with_items(app, &items)?;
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
                id => {
                    if let Some(label) = id.strip_prefix("tray.timer.") {
                        if let Some(action) = TrayTimerAction::ALL
                            .into_iter()
                            .find(|action| action.label() == label)
                        {
                            if let Err(error) = action.emit(app) {
                                eprintln!("Failed to send tray timer action: {error}");
                            }
                        }
                    }
                }
            }
        })
        .build(app)?;
    app.manage(TrayTimerItems { menu, controls });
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
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder.on_window_event(close_timer_to_tray);
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(DevMode::default())
        .invoke_handler(tauri::generate_handler![
            greet,
            get_dev_mode,
            confirm_timer_completion,
            set_tray_countdown,
            timer_preferences::load_preferences,
            timer_preferences::save_preferences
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
