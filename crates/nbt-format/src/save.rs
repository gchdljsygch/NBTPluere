//! Save policy shared by file and region writers.

use crate::Result;
use std::path::{Path, PathBuf};
use std::str::FromStr;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BackupPolicy {
    /// Replace a sibling `<name>.bak` before publishing (the historic default).
    #[default]
    Bak,
    /// Create a uniquely named `<name>.<timestamp>.bak` sibling.
    Timestamp,
    /// Publish without creating a backup.
    Never,
}

impl FromStr for BackupPolicy {
    type Err = ();

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        match value {
            "bak" => Ok(Self::Bak),
            "timestamp" => Ok(Self::Timestamp),
            "never" | "none" => Ok(Self::Never),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SaveOptions {
    pub backup: BackupPolicy,
    /// When set, backups are placed in this directory instead of next to the
    /// destination. The directory is created on demand.
    pub backup_dir: Option<PathBuf>,
}

/// Backups and removes a regular file. The default policy preserves a sibling
/// `.bak`; `never` explicitly opts out of that recovery copy.
pub fn delete_file_with_options(path: impl AsRef<Path>, options: SaveOptions) -> Result<()> {
    crate::atomic_save::delete_with_options(path.as_ref(), options)
}
