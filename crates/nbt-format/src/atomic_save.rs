//! Publish a complete file and retain the previous bytes in a sibling `.bak`.
use crate::Result;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tempfile::NamedTempFile;

pub(crate) fn replace<T>(path: &Path, write: impl FnOnce(&mut File) -> Result<T>) -> Result<T> {
    // Serialize backup rotation with publication for saves made by this process.
    static SAVES: Mutex<()> = Mutex::new(());
    let _guard = SAVES.lock().unwrap_or_else(|e| e.into_inner());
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
                return Err(io::Error::new(
                    ErrorKind::PermissionDenied,
                    "destination is read-only",
                )
                .into());
            }
            let mut backup = NamedTempFile::new_in(parent)?;
            io::copy(&mut original, backup.as_file_mut())?;
            backup.as_file().set_permissions(permissions.clone())?;
            next.as_file().set_permissions(permissions)?;
            next.as_file().sync_all()?;
            backup.as_file().sync_all()?;
            let mut name = path.as_os_str().to_owned();
            name.push(".bak");
            let backup_path = PathBuf::from(name);
            backup.persist(&backup_path).map_err(|e| {
                io::Error::new(
                    e.error.kind(),
                    format!(
                        "Could not replace backup {}: {}",
                        backup_path.display(),
                        e.error
                    ),
                )
            })?;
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
}
