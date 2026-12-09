use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)
        .with_context(|| format!("could not open {} for hashing", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn write_checksum(path: &Path) -> Result<std::path::PathBuf> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("artifact name is not valid UTF-8")?;
    let checksum_path = path.with_file_name(format!("{name}.sha256"));
    let hash = sha256_file(path)?;
    fs::write(&checksum_path, format!("{hash}  {name}\n"))
        .with_context(|| format!("could not write {}", checksum_path.display()))?;
    Ok(checksum_path)
}

pub fn create_tar_gz(source: &Path, output: &Path, root_name: &str) -> Result<()> {
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = File::create(output)
        .with_context(|| format!("could not create archive {}", output.display()))?;
    let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut archive = tar::Builder::new(encoder);
    archive
        .append_dir_all(root_name, source)
        .with_context(|| format!("could not archive {}", source.display()))?;
    archive.into_inner()?.finish()?;
    Ok(())
}

pub fn write_text(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, text).with_context(|| format!("could not write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use tempfile::tempdir;

    #[test]
    fn writes_sha256_checksums_in_standard_format() {
        let directory = tempdir().unwrap();
        let artifact = directory.path().join("artifact.bin");
        fs::write(&artifact, b"abc").unwrap();

        assert_eq!(
            sha256_file(&artifact).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let checksum = write_checksum(&artifact).unwrap();
        assert_eq!(
            fs::read_to_string(checksum).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  artifact.bin\n"
        );
    }

    #[test]
    fn creates_a_tar_gz_with_the_requested_root_directory() {
        let directory = tempdir().unwrap();
        let source = directory.path().join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("file.txt"), b"payload").unwrap();
        let output = directory.path().join("artifact.tar.gz");

        create_tar_gz(&source, &output, "package-root").unwrap();

        let file = File::open(output).unwrap();
        let decoder = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(decoder);
        let mut found = false;
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            if entry.path().unwrap().to_string_lossy() == "package-root/file.txt" {
                let mut contents = String::new();
                entry.read_to_string(&mut contents).unwrap();
                assert_eq!(contents, "payload");
                found = true;
            }
        }
        assert!(found);
    }
}
