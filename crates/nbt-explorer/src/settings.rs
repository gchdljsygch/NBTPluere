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
//! Besides the two lists, the port persists the interface scale so a window
//! that was enlarged (or shrunk) opens the same way next time.

use nbt_text::Lang;
use std::path::PathBuf;

/// Interface scale used when no scale has been saved yet.
///
/// 1.0 is the 96-DPI design size of the WinForms original.  The port starts
/// 25% larger so text and icons stay comfortable on today's high-DPI
/// displays; the View menu and Ctrl +/− change it at runtime.
pub const DEFAULT_UI_SCALE: f32 = 1.25;
/// Smallest interface scale the UI accepts (75%).
pub const MIN_UI_SCALE: f32 = 0.75;
/// Largest interface scale the UI accepts (250%).
pub const MAX_UI_SCALE: f32 = 2.5;
/// Step of the "Zoom In" / "Zoom Out" commands (10%).
const UI_SCALE_STEP: f32 = 0.1;

#[derive(Clone)]
pub struct Settings {
    pub language: Lang,
    pub recent_files: Vec<String>,
    pub recent_directories: Vec<String>,
    /// Last folder used by "Open Folder..." (runtime only in the original).
    pub open_folder_path: Option<String>,
    /// Interface scale (the egui zoom factor) used for the next session.
    pub ui_scale: f32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            language: Lang::default(),
            recent_files: Vec::new(),
            recent_directories: Vec::new(),
            open_folder_path: None,
            ui_scale: DEFAULT_UI_SCALE,
        }
    }
}

/// Rounds `scale` to a whole percent and clamps it to what the UI supports.
///
/// Non-finite values (e.g. from a corrupted settings file) fall back to the
/// default instead of poisoning the egui layout.
pub fn clamp_ui_scale(scale: f32) -> f32 {
    if !scale.is_finite() {
        return DEFAULT_UI_SCALE;
    }
    let percent = (scale * 100.0).round();
    (percent / 100.0).clamp(MIN_UI_SCALE, MAX_UI_SCALE)
}

/// Moves `scale` by `steps` zoom steps of 10% and clamps the result.
pub fn step_ui_scale(scale: f32, steps: i32) -> f32 {
    clamp_ui_scale(scale + steps as f32 * UI_SCALE_STEP)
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
        Settings::parse(&text)
    }

    /// Parses the `settings.ini` layout written by [`Settings::to_text`].
    ///
    /// Unknown sections and keys are ignored, so an older file that only has
    /// the two lists keeps working and just yields the default scale.
    fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        let mut section = "";
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            match line {
                "[files]" => section = "files",
                "[directories]" => section = "directories",
                "[ui]" => section = "ui",
                _ if line.starts_with('[') && line.ends_with(']') => section = "",
                _ if line.is_empty() || line.starts_with(';') => {}
                _ => match section {
                    "files" => settings.recent_files.push(line.to_string()),
                    "directories" => settings.recent_directories.push(line.to_string()),
                    "ui" => {
                        if let Some(code) = line.strip_prefix("language=") {
                            settings.language = Lang::from_code(code.trim()).unwrap_or_default();
                        } else if let Some(value) = line.strip_prefix("scale=") {
                            if let Ok(scale) = value.trim().parse::<f32>() {
                                settings.ui_scale = clamp_ui_scale(scale);
                            }
                        }
                    }
                    _ => {}
                },
            }
        }
        settings.recent_files.truncate(5);
        settings.recent_directories.truncate(5);
        settings
    }

    fn to_text(&self) -> String {
        // `[ui]` goes first: older builds only understand the two lists and
        // ignore lines outside a section, so they will not turn the new keys
        // into bogus recent entries if a settings file is downgraded.
        let mut text = String::from("[ui]\r\n");
        text.push_str(&format!("scale={}\r\n", self.ui_scale));
        text.push_str(&format!("language={}\r\n", self.language.code()));
        text.push_str("[files]\r\n");
        for entry in &self.recent_files {
            text.push_str(entry);
            text.push_str("\r\n");
        }
        text.push_str("[directories]\r\n");
        for entry in &self.recent_directories {
            text.push_str(entry);
            text.push_str("\r\n");
        }
        text
    }

    pub fn save(&self) {
        let Some(path) = settings_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, self.to_text());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_a_larger_interface() {
        let settings = Settings::default();
        assert_eq!(settings.ui_scale, DEFAULT_UI_SCALE);
        assert!(settings.ui_scale > 1.0);
    }

    #[test]
    fn parses_lists_and_scale() {
        let text = "[files]\r\nE:\\a.dat\r\nE:\\b.dat\r\n\
                    [directories]\r\nE:\\saves\r\n\
                    [ui]\r\nscale=1.5\r\n";
        let settings = Settings::parse(text);
        assert_eq!(settings.recent_files, vec!["E:\\a.dat", "E:\\b.dat"]);
        assert_eq!(settings.recent_directories, vec!["E:\\saves"]);
        assert_eq!(settings.ui_scale, 1.5);
    }

    #[test]
    fn missing_scale_keeps_the_default() {
        let settings = Settings::parse("[files]\r\nE:\\a.dat\r\n");
        assert_eq!(settings.ui_scale, DEFAULT_UI_SCALE);
    }

    #[test]
    fn rejects_out_of_range_and_garbage_scales() {
        assert_eq!(
            Settings::parse("[ui]\r\nscale=99\r\n").ui_scale,
            MAX_UI_SCALE
        );
        assert_eq!(
            Settings::parse("[ui]\r\nscale=0.1\r\n").ui_scale,
            MIN_UI_SCALE
        );
        assert_eq!(
            Settings::parse("[ui]\r\nscale=abc\r\n").ui_scale,
            DEFAULT_UI_SCALE
        );
        assert_eq!(
            Settings::parse("[ui]\r\nscale=NaN\r\n").ui_scale,
            DEFAULT_UI_SCALE
        );
    }

    #[test]
    fn round_trips_through_the_file_format() {
        let mut settings = Settings::default();
        settings.recent_files.push("E:\\a.dat".to_string());
        settings.recent_directories.push("E:\\saves".to_string());
        settings.ui_scale = 1.75;
        settings.language = Lang::ZhCn;
        let text = settings.to_text();
        // Older builds ignore lines outside a section, so the new keys must not
        // hide among the two path lists.
        assert!(text.starts_with("[ui]\r\nscale=1.75\r\nlanguage=zh-CN\r\n[files]\r\n"));
        let parsed = Settings::parse(&text);
        assert_eq!(parsed.recent_files, settings.recent_files);
        assert_eq!(parsed.recent_directories, settings.recent_directories);
        assert_eq!(parsed.ui_scale, 1.75);
        assert_eq!(parsed.language, Lang::ZhCn);
    }

    #[test]
    fn steps_are_ten_percent_and_clamped() {
        assert_eq!(step_ui_scale(1.25, 1), 1.35);
        assert_eq!(step_ui_scale(1.25, -1), 1.15);
        assert_eq!(step_ui_scale(MAX_UI_SCALE, 1), MAX_UI_SCALE);
        assert_eq!(step_ui_scale(MIN_UI_SCALE, -1), MIN_UI_SCALE);
    }
}
