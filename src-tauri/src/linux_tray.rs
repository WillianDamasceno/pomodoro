use super::TrayTimerAction;
use gtk::prelude::*;
use ksni::{blocking::TrayMethods, menu::StandardItem};
use tauri::Manager;

struct PomodoroTray {
    app: tauri::AppHandle,
    icon: ksni::Icon,
    time: String,
    primary_action: TrayTimerAction,
    controls_enabled: bool,
}

impl PomodoroTray {
    fn show_timer(&self) {
        let token = ksni::current_xdg_activation_token();
        self.dispatch(move |app| show_timer(app, token.as_deref()));
    }

    fn dispatch(
        &self,
        action: impl FnOnce(&tauri::AppHandle) -> tauri::Result<()> + Send + 'static,
    ) {
        let app = self.app.clone();
        if let Err(error) = self.app.run_on_main_thread(move || {
            if let Err(error) = action(&app) {
                eprintln!("System tray action failed: {error}");
            }
        }) {
            eprintln!("Could not dispatch system tray action: {error}");
        }
    }
}

impl ksni::Tray for PomodoroTray {
    fn activate(&mut self, _x: i32, _y: i32) {
        self.show_timer();
    }

    fn id(&self) -> String {
        "pomodoro".into()
    }

    fn title(&self) -> String {
        "Pomodoro".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.icon.clone()]
    }

    fn x_ayatana_label(&self) -> String {
        self.time.clone()
    }

    fn x_ayatana_label_guide(&self) -> String {
        "88:88".into()
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let mut items: Vec<_> = TrayTimerAction::ALL
            .into_iter()
            .map(|action| {
                StandardItem {
                    label: action.label().into(),
                    enabled: self.controls_enabled && action.is_enabled(self.primary_action),
                    visible: action.is_visible(self.primary_action),
                    activate: Box::new(move |tray: &mut Self| {
                        tray.dispatch(move |app| action.emit(app))
                    }),
                    ..Default::default()
                }
                .into()
            })
            .collect();
        items.extend([
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Show Timer".into(),
                activate: Box::new(|tray: &mut Self| tray.show_timer()),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Preferences".into(),
                activate: Box::new(|tray: &mut Self| tray.dispatch(super::open_preferences)),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self| tray.app.exit(0)),
                ..Default::default()
            }
            .into(),
        ]);
        items
    }
}

pub(super) fn set_countdown(
    app: &tauri::AppHandle,
    time: String,
    primary_action: TrayTimerAction,
    controls_enabled: bool,
) {
    if let Some(tray) = app.try_state::<ksni::blocking::Handle<PomodoroTray>>() {
        tray.update(|tray| {
            tray.time = time;
            tray.primary_action = primary_action;
            tray.controls_enabled = controls_enabled;
        });
    }
}

pub(super) fn is_available(app: &tauri::AppHandle) -> bool {
    app.try_state::<ksni::blocking::Handle<PomodoroTray>>()
        .is_some_and(|tray| !tray.is_closed())
}

pub(super) fn set_icon(app: &tauri::AppHandle, image: &tauri::image::Image<'_>) {
    if let Some(tray) = app.try_state::<ksni::blocking::Handle<PomodoroTray>>() {
        let icon = to_tray_icon(image);
        tray.update(move |tray| tray.icon = icon);
    }
}

pub(super) fn show_timer(app: &tauri::AppHandle, token: Option<&str>) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?
        .gtk_window()?;

    // GTK 3 forwards the startup ID to XDG Activation for a mapped Wayland window.
    if let Some(token) = token.filter(|_| window.display().type_().name() == "GdkWaylandDisplay") {
        window.show();
        window.deiconify();
        window.set_startup_id(token);
    } else {
        window.present();
    }
    Ok(())
}

fn to_tray_icon(image: &tauri::image::Image<'_>) -> ksni::Icon {
    ksni::Icon {
        width: image.width() as i32,
        height: image.height() as i32,
        data: image
            .rgba()
            .chunks_exact(4)
            .flat_map(|rgba| [rgba[3], rgba[0], rgba[1], rgba[2]])
            .collect(),
    }
}

pub(super) fn install_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let image = app.default_window_icon().ok_or_else(|| {
        tauri::Error::InvalidIcon(std::io::Error::other("missing Pomodoro window icon"))
    })?;
    let tray = PomodoroTray {
        app: app.handle().clone(),
        icon: to_tray_icon(image),
        time: String::new(),
        primary_action: TrayTimerAction::Start,
        controls_enabled: false,
    };
    app.manage(tray.spawn()?);
    Ok(())
}
