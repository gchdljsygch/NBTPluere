//! Publish a complete file atomically with a configurable backup policy.

use crate::{BackupPolicy, NbtError, Result, SaveOptions};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

static BACKUP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
static FILE_OPERATIONS: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn replace<T>(path: &Path, write: impl FnOnce(&mut File) -> Result<T>) -> Result<T> {
    replace_with_options(path, SaveOptions::default(), write)
}

pub(crate) fn replace_with_options<T>(
    path: &Path,
    options: SaveOptions,
    write: impl FnOnce(&mut File) -> Result<T>,
) -> Result<T> {
    // Serialize backup rotation with publication for saves made by this process.
    let _guard = FILE_OPERATIONS.lock().unwrap_or_else(|e| e.into_inner());
    let path = match fs::canonicalize(path) {
        Ok(path) => path,
        Err(e) if e.kind() == ErrorKind::NotFound => path.to_owned(),
        Err(e) => return Err(e.into()),
    };
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    #[cfg(unix)]
    let directory = File::open(parent)?;
    let mut next = NamedTempFile::new_in(parent)?;
    let result = write(next.as_file_mut())?;
    match File::open(&path) {
        Ok(mut original) => {
            let permissions = original.metadata()?.permissions();
            if permissions.readonly() {
                return Err(NbtError::ReadOnly);
            }
            next.as_file().set_permissions(permissions.clone())?;
            next.as_file().sync_all()?;

            if options.backup != BackupPolicy::Never {
                let backup_path = backup_path(&path, &options)?;
                let backup_parent = backup_path
                    .parent()
                    .filter(|dir| !dir.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                fs::create_dir_all(backup_parent)?;
                let mut backup = NamedTempFile::new_in(backup_parent)?;
                io::copy(&mut original, backup.as_file_mut())?;
                backup.as_file().set_permissions(permissions)?;
                backup.as_file().sync_all()?;
                backup
                    .persist(&backup_path)
                    .map_err(|e| NbtError::ReplaceBackup {
                        path: backup_path.clone(),
                        source: e.error,
                    })?;
                #[cfg(unix)]
                File::open(backup_parent)?.sync_all()?;
            }
            #[cfg(unix)]
            directory.sync_all()?;
        }
        Err(e) if e.kind() == ErrorKind::NotFound => next.as_file().sync_all()?,
        Err(e) => return Err(e.into()),
    }
    next.persist(&path).map_err(|e| e.error)?;
    #[cfg(unix)]
    directory.sync_all()?;
    Ok(result)
}

/// Creates the configured backup before removing a file. A backup failure
/// leaves the original untouched.
pub(crate) fn delete_with_options(path: &Path, options: SaveOptions) -> Result<()> {
    let _guard = FILE_OPERATIONS.lock().unwrap_or_else(|e| e.into_inner());
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut original = File::open(&path)?;
    let metadata = original.metadata()?;
    if !metadata.is_file() {
        return Err(NbtError::Io(io::Error::new(
            ErrorKind::InvalidInput,
            "path is not a regular file",
        )));
    }
    let permissions = metadata.permissions();
    if permissions.readonly() {
        return Err(NbtError::ReadOnly);
    }
    #[cfg(unix)]
    let directory = File::open(
        path.parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;

    if options.backup != BackupPolicy::Never {
        let backup_path = backup_path(&path, &options)?;
        let backup_parent = backup_path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(backup_parent)?;
        let mut backup = NamedTempFile::new_in(backup_parent)?;
        io::copy(&mut original, backup.as_file_mut())?;
        backup.as_file().set_permissions(permissions)?;
        backup.as_file().sync_all()?;
        backup
            .persist(&backup_path)
            .map_err(|e| NbtError::ReplaceBackup {
                path: backup_path.clone(),
                source: e.error,
            })?;
        #[cfg(unix)]
        File::open(backup_parent)?.sync_all()?;
    }

    drop(original);
    fs::remove_file(&path)?;
    #[cfg(unix)]
    directory.sync_all()?;
    Ok(())
}

fn backup_path(path: &Path, options: &SaveOptions) -> Result<PathBuf> {
    let directory = options
        .backup_dir
        .clone()
        .unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).to_path_buf());
    let file_name = path.file_name().ok_or(NbtError::Io(io::Error::other(
        "destination has no file name",
    )))?;
    let mut name = file_name.to_os_string();
    match options.backup {
        BackupPolicy::Bak => name.push(".bak"),
        BackupPolicy::Timestamp => {
            let duration = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let sequence = BACKUP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            name.push(format!(
                ".{}.{}.{}.bak",
                duration.as_secs(),
                duration.subsec_nanos(),
                sequence
            ));
        }
        BackupPolicy::Never => unreachable!("never has no backup path"),
    }
    Ok(directory.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn partial_write_cannot_publish_or_rotate_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("level.dat");
        let backup = dir.path().join("level.dat.bak");
        for bytes in [b"first".as_slice(), b"second"] {
            replace(&path, |f| Ok(f.write_all(bytes)?)).unwrap();
        }
        let result: Result<()> = replace(&path, |f| {
            f.write_all(b"incomplete")?;
            Err(io::Error::other("injected write failure").into())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read(&backup).unwrap(), b"first");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        replace(&path, |f| Ok(f.write_all(b"third")?)).unwrap();
        assert_eq!(fs::read(backup).unwrap(), b"second");
    }

    #[test]
    fn delete_backs_up_before_removing_and_honors_never() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("level.dat");
        fs::write(&path, b"original").unwrap();
        delete_with_options(&path, SaveOptions::default()).unwrap();
        assert!(!path.exists());
        assert_eq!(
            fs::read(dir.path().join("level.dat.bak")).unwrap(),
            b"original"
        );

        let path = dir.path().join("without-backup.dat");
        fs::write(&path, b"original").unwrap();
        delete_with_options(
            &path,
            SaveOptions {
                backup: BackupPolicy::Never,
                backup_dir: None,
            },
        )
        .unwrap();
        assert!(!path.exists());
        assert!(!dir.path().join("without-backup.dat.bak").exists());
    }

    #[test]
    fn delete_backup_failure_leaves_the_original_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("level.dat");
        fs::write(&path, b"original").unwrap();
        let blocked_parent = dir.path().join("not-a-directory");
        fs::write(&blocked_parent, b"blocked").unwrap();
        let result = delete_with_options(
            &path,
            SaveOptions {
                backup: BackupPolicy::Bak,
                backup_dir: Some(blocked_parent),
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
    }

    #[test]
    fn backup_modes_and_directory_are_honored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("level.dat");
        fs::write(&path, b"old").unwrap();

        let never = SaveOptions {
            backup: BackupPolicy::Never,
            backup_dir: None,
        };
        replace_with_options(&path, never, |f| Ok(f.write_all(b"new")?)).unwrap();
        assert!(!path.with_file_name("level.dat.bak").exists());

        let backup_dir = dir.path().join("backups");
        let timestamp = SaveOptions {
            backup: BackupPolicy::Timestamp,
            backup_dir: Some(backup_dir.clone()),
        };
        replace_with_options(&path, timestamp, |f| Ok(f.write_all(b"newer")?)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"newer");
        let backups = fs::read_dir(backup_dir)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(backups[0].path()).unwrap(), b"new");
    }
}
