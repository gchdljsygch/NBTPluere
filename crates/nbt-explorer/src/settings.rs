//! User settings.
//!
//! The original stores `RecentFiles` / `RecentDirectories` in .NET's user
//! configuration (`%APPDATA%\NBTExplorer\...\user.config`) through
//! `Settings.Default`.  The Rust port keeps the same values in a small text
//! file under the application data directory:
//!
//! * Windows: `%APPDATA%\NBTExplorer\settings.ini`
//! * other platforms: `$XDG_CONFIG_HOME/nbtexplorer/settings.ini` (or
//!   `$HOME/.config/nbtexplorer/settings.ini`)
//!
//! Only these two lists are persisted, matching `Settings.settings`.

use std::path::PathBuf;

#[derive(Default, Clone)]
pub struct Settings {
    pub recent_files: Vec<String>,
    pub recent_directories: Vec<String>,
    /// Last folder used by "Open Folder..." (runtime only in the original).
    pub open_folder_path: Option<String>,
}

fn settings_path() -> Option<PathBuf> {
    if cfg!(windows) {
        let app_data = std::env::var_os("APPDATA")?;
        let mut path = PathBuf::from(app_data);
        path.push("NBTExplorer");
        path.push("settings.ini");
        Some(path)
    } else {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(base.join("nbtexplorer").join("settings.ini"))
    }
}

impl Settings {
    pub fn load() -> Settings {
        let Some(path) = settings_path() else {
            return Settings::default();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Settings::default();
        };
        let mut settings = Settings::default();
        let mut section = "";
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            match line {
                "[files]" => section = "files",
                "[directories]" => section = "directories",
                _ if line.is_empty() || line.starts_with(';') => {}
                _ => match section {
                    "files" => settings.recent_files.push(line.to_string()),
                    "directories" => settings.recent_directories.push(line.to_string()),
                    _ => {}
                },
            }
        }
        settings.recent_files.truncate(5);
        settings.recent_directories.truncate(5);
        settings
    }

    pub fn save(&self) {
        let Some(path) = settings_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut text = String::from("[files]\r\n");
        for entry in &self.recent_files {
            text.push_str(entry);
            text.push_str("\r\n");
        }
        text.push_str("[directories]\r\n");
        for entry in &self.recent_directories {
            text.push_str(entry);
            text.push_str("\r\n");
        }
        let _ = std::fs::write(path, text);
    }

    /// `MainForm.AddPathToHistory`: dedupe, cap at five, newest first.
    pub fn add_recent(list: &mut Vec<String>, entry: &str) {
        if let Some(position) = list.iter().position(|item| item == entry) {
            list.remove(position);
        }
        while list.len() >= 5 {
            list.pop();
        }
        list.insert(0, entry.to_string());
    }
}
