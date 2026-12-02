use super::App;
use crate::{dialogs::MessageBoxState, settings};
use nbt_model::{NodeId, NodeStore};
use std::path::Path;

pub(super) enum Pending {
    OpenFileDialog,
    OpenFolderDialog,
    OpenPaths(Vec<String>),
    OpenMinecraft,
    Refresh(NodeId),
    Exit,
}

impl App {
    pub(crate) fn open_paths(&mut self, paths: Vec<String>) {
        self.schedule(
            "Opening files...",
            move |store| {
                let failures = store.open_paths(&paths);
                (paths, failures)
            },
            |app, (paths, failures)| app.finish_open(paths, failures),
        );
    }

    fn finish_open(&mut self, paths: Vec<String>, fail_count: usize) {
        self.search_session = None;
        self.replace_window = None;
        self.dialog = None;
        for path in &paths {
            let path_ref = Path::new(path);
            if path_ref.is_dir() {
                settings::Settings::add_recent(&mut self.settings.recent_directories, path);
            } else if path_ref.is_file() {
                settings::Settings::add_recent(&mut self.settings.recent_files, path);
            }
        }
        self.settings.save();
        self.selected.clear();
        self.primary = None;
        self.anchor = None;

        if fail_count > 0 {
            self.show_message("", "One or more selected files failed to open.");
        }
    }

    pub(crate) fn open_minecraft_directory(&mut self) {
        let mut roaming = std::env::var("APPDATA").unwrap_or_default();
        if !Path::new(&roaming).is_dir() {
            roaming = std::env::var("USERPROFILE")
                .map(|profile| format!("{profile}\\AppData\\Roaming"))
                .unwrap_or_default();
        }
        let mut saves = std::path::PathBuf::from(roaming)
            .join(".minecraft")
            .join("saves");
        if !saves.is_dir() {
            // .NET Framework resolves SpecialFolder.MyComputer to an empty
            // string, so the original opens an empty path and shows a tree with
            // no nodes.
            saves = std::path::PathBuf::new();
        }
        self.open_paths(vec![saves.to_string_lossy().into_owned()]);
    }

    pub(super) fn save_all(&mut self) {
        self.schedule("Saving...", NodeStore::save_all_roots, |app, result| {
            if let Err(error) = result {
                app.show_message("", &error);
            }
        });
    }

    pub(super) fn confirm(&mut self, suffix: &str, pending: Pending) {
        if self.store.has_modifications() {
            self.message = Some(MessageBoxState {
                title: "Unsaved Changes".to_string(),
                message: format!("You currently have unsaved changes.  {suffix}"),
                ok_cancel: true,
            });
            self.message_ok = Some(pending);
        } else {
            self.execute_pending(pending);
        }
    }

    pub(super) fn execute_pending(&mut self, pending: Pending) {
        match pending {
            Pending::OpenFileDialog => {
                let files = rfd::FileDialog::new()
                    .add_filter("All Files", &["*"])
                    .add_filter(
                        "NBT Files (*.dat, *.schematic)",
                        &["dat", "nbt", "schematic"],
                    )
                    .add_filter("Region Files (*.mca, *.mcr)", &["mca", "mcr"])
                    .pick_files();
                if let Some(files) = files {
                    let paths = files
                        .into_iter()
                        .map(|path| path.to_string_lossy().into_owned())
                        .collect();
                    self.open_paths(paths);
                }
            }
            Pending::OpenFolderDialog => {
                let mut dialog = rfd::FileDialog::new();
                if let Some(start) = self.settings.open_folder_path.as_ref() {
                    dialog = dialog.set_directory(start);
                }
                if let Some(folder) = dialog.pick_folder() {
                    let text = folder.to_string_lossy().into_owned();
                    self.settings.open_folder_path = Some(text.clone());
                    self.open_paths(vec![text]);
                }
            }
            Pending::OpenPaths(paths) => self.open_paths(paths),
            Pending::OpenMinecraft => self.open_minecraft_directory(),
            Pending::Refresh(node) => {
                self.schedule(
                    "Refreshing...",
                    move |store| {
                        if store.is_alive(node) {
                            store.refresh(node);
                        }
                    },
                    |_, _| (),
                );
            }
            Pending::Exit => {
                self.settings.save();
                self.close_requested = true;
            }
        }
    }

    pub(super) fn open_in_explorer(&mut self, path: &Path) {
        let result = if cfg!(windows) {
            std::process::Command::new("explorer").arg(path).spawn()
        } else if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg(path).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(path).spawn()
        };
        if let Err(error) = result {
            let text = error.to_string();
            self.show_message("Can't open directory", &text);
        }
    }
}
