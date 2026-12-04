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
fn show_timer_on_completion(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(desktop)]
    if timer_preferences::load_preferences(app.clone())
        .ok()
        .flatten()
        .is_none_or(|preferences| preferences.show_timer_on_completion)
    {
        let handle = app.clone();
        app.run_on_main_thread(move || {
            #[cfg(target_os = "linux")]
            let restored = linux_tray::show_timer(&handle, None);
            #[cfg(not(target_os = "linux"))]
            let restored = show_timer(&handle);
            if let Err(error) = restored {
                eprintln!("Failed to show the timer window on completion: {error}");
            }
        })
        .map_err(|error| error.to_string())?;
    }
    #[cfg(not(desktop))]
    let _ = app;
    Ok(())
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

#[cfg(desktop)]
fn tray_icon_with_color(
    image: &tauri::image::Image<'_>,
    color: [u8; 3],
) -> tauri::image::Image<'static> {
    const TOMATO_COLOR: [u8; 3] = [174, 53, 40];
    const LEAF_RED: i32 = 58;
    let red_range = i32::from(TOMATO_COLOR[0]) - LEAF_RED;
    let mut rgba = image.rgba().to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        // Recolor the tomato while preserving the leaf and their antialiased boundary.
        let tomato_weight = (i32::from(pixel[0]) - LEAF_RED).clamp(0, red_range);
        for (channel, (original, target)) in
            pixel.iter_mut().zip(TOMATO_COLOR.into_iter().zip(color))
        {
            let adjustment = (i32::from(target) - i32::from(original)) * tomato_weight / red_range;
            *channel = (i32::from(*channel) + adjustment).clamp(0, 255) as u8;
        }
    }
    tauri::image::Image::new_owned(rgba, image.width(), image.height())
}

#[tauri::command]
fn set_tray_icon_color(app: tauri::AppHandle, color: [u8; 3]) -> Result<(), String> {
    #[cfg(desktop)]
    if let Some(image) = app.default_window_icon() {
        let icon = tray_icon_with_color(image, color);
        #[cfg(target_os = "linux")]
        linux_tray::set_icon(&app, &icon);
        #[cfg(not(target_os = "linux"))]
        if let Some(tray) = app.tray_by_id("pomodoro") {
            tray.set_icon(Some(icon))
                .map_err(|error| error.to_string())?;
        }
    }
    #[cfg(not(desktop))]
    let _ = (app, color);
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
fn shape_uncomposited_window(window: &gtk::ApplicationWindow) {
    use gtk::{cairo, prelude::*};

    let Some(surface) = window.window() else {
        return;
    };
    if surface.state().intersects(FLUSH_WINDOW_STATES) {
        surface.shape_combine_region(None, 0, 0);
        return;
    }

    let width = window.allocated_width();
    let height = window.allocated_height();
    let radius = TIMER_CORNER_RADIUS.min(width / 2).min(height / 2);
    let shape = cairo::Region::create_rectangle(&cairo::RectangleInt::new(
        0,
        radius,
        width,
        height - 2 * radius,
    ));
    for y in 0..radius {
        let distance = f64::from(radius - y) - 0.5;
        let inset = (f64::from(radius) - (f64::from(radius * radius) - distance * distance).sqrt())
            .round() as i32;
        for row in [y, height - 1 - y] {
            let _ =
                shape.union_rectangle(&cairo::RectangleInt::new(inset, row, width - 2 * inset, 1));
        }
    }
    surface.shape_combine_region(Some(&shape), 0, 0);
}

#[cfg(target_os = "linux")]
const TIMER_CORNER_RADIUS: i32 = 16;

#[cfg(target_os = "linux")]
const FLUSH_WINDOW_STATES: gtk::gdk::WindowState = gtk::gdk::WindowState::MAXIMIZED
    .union(gtk::gdk::WindowState::FULLSCREEN)
    .union(gtk::gdk::WindowState::TILED);

#[cfg(target_os = "linux")]
fn sync_timer_webview_corners(webview: &tauri::WebviewWindow, window: &gtk::ApplicationWindow) {
    use gtk::prelude::*;

    let windowed = window
        .window()
        .is_none_or(|surface| !surface.state().intersects(FLUSH_WINDOW_STATES));
    let radius = if windowed { TIMER_CORNER_RADIUS } else { 0 };
    if let Err(error) = webview.eval(format!(
        "document.documentElement.style.setProperty('--timer-window-clip', 'inset(0 round {radius}px)')"
    )) {
        eprintln!("Could not update timer window clipping: {error}");
    }
}

#[cfg(target_os = "linux")]
fn round_timer_corners(
    webview: &tauri::WebviewWindow,
    window: &gtk::ApplicationWindow,
) -> tauri::Result<()> {
    use gtk::{cairo, prelude::*};
    use std::f64::consts::FRAC_PI_2;

    let Some(screen) = WidgetExt::screen(window) else {
        return Ok(());
    };
    if !screen.is_composited() {
        // Without a compositor, the X11 window needs a shape instead of alpha blending.
        window.connect_map(shape_uncomposited_window);
        window.connect_size_allocate(|window, _| shape_uncomposited_window(window));
        window.connect_window_state_event(|window, _| {
            shape_uncomposited_window(window);
            gtk::glib::Propagation::Proceed
        });
        return Ok(());
    }

    // Match the page background so the webview's rounded corners join the sliding title bar.
    let styles = gtk::CssProvider::new();
    styles
        .load_from_data(
            format!(
                "window.pomodoro {{ background: transparent; transition: none; }}
                 window.pomodoro > decoration, window.pomodoro headerbar {{ transition: none; }}
                 window.pomodoro.csd:not(.maximized):not(.fullscreen):not(.tiled) > decoration {{
                     background-color: #fbf7ef;
                     background-image: none;
                     border-radius: {TIMER_CORNER_RADIUS}px;
                 }}
                 window.pomodoro.csd:not(.maximized):not(.fullscreen):not(.tiled) headerbar {{
                     border-radius: {TIMER_CORNER_RADIUS}px {TIMER_CORNER_RADIUS}px 0 0;
                 }}"
            )
            .as_bytes(),
        )
        .map_err(|error| tauri::Error::Setup(Box::<dyn std::error::Error>::from(error).into()))?;
    window.style_context().add_class("pomodoro");
    gtk::StyleContext::add_provider_for_screen(
        &screen,
        &styles,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    // Clip the page itself so WebKit cannot refill the corners on a later repaint.
    webview
        .as_ref()
        .set_background_color(Some(tauri::window::Color(0, 0, 0, 0)))?;
    let state_webview = webview.clone();
    window.connect_window_state_event(move |window, event| {
        if event.changed_mask().intersects(FLUSH_WINDOW_STATES) {
            sync_timer_webview_corners(&state_webview, window);
        }
        gtk::glib::Propagation::Proceed
    });
    sync_timer_webview_corners(webview, window);

    // GTK rounds the decoration, but its child widgets can paint over the corners.
    window.connect_local("draw", true, |args| {
        let window = args[0].get::<gtk::ApplicationWindow>().unwrap();
        let cr = args[1].get::<cairo::Context>().unwrap();
        if let (Some(surface), Some(body), Some(titlebar)) =
            (window.window(), window.child(), window.titlebar())
        {
            if !surface.state().intersects(FLUSH_WINDOW_STATES)
                && gtk::cairo_should_draw_window(&cr, &surface)
            {
                let body = body.allocation();
                let left = f64::from(body.x());
                let top = f64::from(body.y().min(titlebar.allocation().y()));
                let right = left + f64::from(body.width());
                let bottom = f64::from(body.y() + body.height());
                let radius = f64::from(TIMER_CORNER_RADIUS)
                    .min((right - left) / 2.0)
                    .min((bottom - top) / 2.0);

                cr.set_operator(cairo::Operator::Clear);
                cr.set_fill_rule(cairo::FillRule::EvenOdd);
                cr.rectangle(left, top, right - left, bottom - top);
                cr.new_sub_path();
                cr.arc(right - radius, top + radius, radius, -FRAC_PI_2, 0.0);
                cr.arc(right - radius, bottom - radius, radius, 0.0, FRAC_PI_2);
                cr.arc(
                    left + radius,
                    bottom - radius,
                    radius,
                    FRAC_PI_2,
                    2.0 * FRAC_PI_2,
                );
                cr.arc(
                    left + radius,
                    top + radius,
                    radius,
                    2.0 * FRAC_PI_2,
                    3.0 * FRAC_PI_2,
                );
                cr.close_path();
                let _ = cr.fill();
            }
        }
        Some(false.to_value())
    });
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
    let revealer = gtk::Revealer::new();
    revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    revealer.set_transition_duration(180);
    revealer.add(&titlebar);
    native_window.set_titlebar(Some(&revealer));
    revealer.show_all();

    let update_titlebar = {
        let window = native_window.downgrade();
        let revealer = revealer.downgrade();
        let menu = menu.downgrade();
        move || {
            if let (Some(window), Some(revealer), Some(menu)) =
                (window.upgrade(), revealer.upgrade(), menu.upgrade())
            {
                revealer.set_reveal_child(window.is_active() || menu.is_mapped());
            }
        }
    };
    native_window.connect_is_active_notify({
        let update_titlebar = update_titlebar.clone();
        move |_| update_titlebar()
    });
    menu.connect_map({
        let update_titlebar = update_titlebar.clone();
        move |_| update_titlebar()
    });
    menu.connect_unmap({
        let update_titlebar = update_titlebar.clone();
        move |_| update_titlebar()
    });
    update_titlebar();

    round_timer_corners(window, &native_window)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder.on_window_event(close_timer_to_tray);
    #[cfg(target_os = "linux")]
    let builder = builder.on_page_load(|webview, payload| {
        use gtk::prelude::*;

        if webview.label() == "main" && payload.event() == tauri::webview::PageLoadEvent::Finished {
            let app = webview.app_handle().clone();
            let _ = webview.run_on_main_thread(move || {
                if let Some(webview) = app.get_webview_window("main")
                    && let Ok(window) = webview.gtk_window()
                    && window.style_context().has_class("pomodoro")
                {
                    sync_timer_webview_corners(&webview, &window);
                }
            });
        }
    });
    builder
        .plugin(tauri_plugin_opener::init())
        .manage(DevMode::default())
        .invoke_handler(tauri::generate_handler![
            greet,
            get_dev_mode,
            show_timer_on_completion,
            set_tray_countdown,
            set_tray_icon_color,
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
