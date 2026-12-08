//! Save policy shared by file and region writers.

use std::path::PathBuf;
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

    fn from_str(value: &str) -> Result<Self, Self::Err> {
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
