use std::{fs, io, path::PathBuf};
use tauri::{Emitter, Manager};

#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TimerDurations {
    focus: u8,
    short_break: u8,
    long_break: u8,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppPreferences {
    #[serde(flatten)]
    durations: TimerDurations,
    #[serde(default)]
    pub(crate) keep_running_in_background: bool,
    #[serde(default = "default_show_timer_on_completion")]
    pub(crate) show_timer_on_completion: bool,
}

fn default_show_timer_on_completion() -> bool {
    true
}

impl TimerDurations {
    fn is_valid(&self) -> bool {
        [self.focus, self.short_break, self.long_break]
            .into_iter()
            .all(|minutes| (1..=99).contains(&minutes))
    }
}

fn settings_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("timer-durations.json"))
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn load_preferences(app: tauri::AppHandle) -> Result<Option<AppPreferences>, String> {
    match fs::read(settings_path(&app)?) {
        Ok(content) => Ok(serde_json::from_slice::<AppPreferences>(&content)
            .ok()
            .filter(|preferences| preferences.durations.is_valid())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
pub fn save_preferences(app: tauri::AppHandle, preferences: AppPreferences) -> Result<(), String> {
    if !preferences.durations.is_valid() {
        return Err("Timer durations must be between 1 and 99 minutes.".into());
    }

    let path = settings_path(&app)?;
    let directory = path.parent().ok_or("Missing preferences directory")?;
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let mut pending =
        tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;
    serde_json::to_writer(pending.as_file_mut(), &preferences)
        .map_err(|error| error.to_string())?;
    pending
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    pending.persist(path).map_err(|error| error.to_string())?;

    if let Err(error) = app.emit_to(
        tauri::EventTarget::webview_window("main"),
        "timer-durations-changed",
        preferences.durations,
    ) {
        eprintln!("Could not send updated timer durations: {error}");
    }
    Ok(())
}
