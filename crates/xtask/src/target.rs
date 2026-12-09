use anyhow::{bail, Context, Result};
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    Macos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub triple: String,
    pub os: Os,
    pub arch: Arch,
}

impl Target {
    pub fn parse(triple: &str) -> Result<Self> {
        let (os, arch) = match triple {
            "x86_64-pc-windows-msvc" | "x86_64-pc-windows-gnu" => {
                (Os::Windows, Arch::X86_64)
            }
            "x86_64-unknown-linux-gnu" => (Os::Linux, Arch::X86_64),
            "aarch64-unknown-linux-gnu" => (Os::Linux, Arch::Aarch64),
            "x86_64-apple-darwin" => (Os::Macos, Arch::X86_64),
            "aarch64-apple-darwin" => (Os::Macos, Arch::Aarch64),
            _ => bail!(
                "unsupported target '{triple}'; supported targets are Windows x64, Linux x86_64/aarch64, and macOS x86_64/aarch64"
            ),
        };
        Ok(Self {
            triple: triple.to_owned(),
            os,
            arch,
        })
    }

    pub fn host() -> Result<Self> {
        let output = Command::new("rustc")
            .arg("-vV")
            .output()
            .context("could not run rustc -vV")?;
        if !output.status.success() {
            bail!("rustc -vV failed with {}", output.status);
        }
        let stdout =
            String::from_utf8(output.stdout).context("rustc -vV returned invalid UTF-8")?;
        let host = stdout
            .lines()
            .find_map(|line| line.strip_prefix("host: "))
            .context("rustc -vV did not report a host target")?;
        Self::parse(host.trim())
    }

    pub fn binary_name(&self, name: &str) -> String {
        if self.os == Os::Windows {
            format!("{name}.exe")
        } else {
            name.to_owned()
        }
    }

    pub fn artifact_suffix(&self) -> &'static str {
        match (self.os, self.arch) {
            (Os::Windows, Arch::X86_64) => "win64",
            (Os::Windows, Arch::Aarch64) => "win-arm64",
            (Os::Linux, Arch::X86_64) => "linux-x86_64",
            (Os::Linux, Arch::Aarch64) => "linux-aarch64",
            (Os::Macos, Arch::X86_64) => "macos-x86_64",
            (Os::Macos, Arch::Aarch64) => "macos-arm64",
        }
    }

    pub fn deb_arch(&self) -> Result<&'static str> {
        match (self.os, self.arch) {
            (Os::Linux, Arch::X86_64) => Ok("amd64"),
            (Os::Linux, Arch::Aarch64) => Ok("arm64"),
            _ => bail!("Debian architecture is only available for Linux targets"),
        }
    }

    pub fn default_binary_dir(&self, root: &std::path::Path, host: &Self) -> PathBuf {
        if self == host {
            root.join("target").join("release")
        } else {
            root.join("target").join(&self.triple).join("release")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_targets() {
        for triple in [
            "x86_64-pc-windows-msvc",
            "x86_64-pc-windows-gnu",
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-gnu",
            "x86_64-apple-darwin",
            "aarch64-apple-darwin",
        ] {
            assert!(Target::parse(triple).is_ok(), "{triple}");
        }
    }

    #[test]
    fn rejects_unknown_targets() {
        assert!(Target::parse("wasm32-unknown-unknown").is_err());
    }

    #[test]
    fn maps_artifact_names_and_debian_architectures() {
        assert_eq!(
            Target::parse("x86_64-pc-windows-msvc")
                .unwrap()
                .artifact_suffix(),
            "win64"
        );
        assert_eq!(
            Target::parse("aarch64-unknown-linux-gnu")
                .unwrap()
                .deb_arch()
                .unwrap(),
            "arm64"
        );
        assert_eq!(
            Target::parse("aarch64-apple-darwin")
                .unwrap()
                .binary_name("nbtexplorer"),
            "nbtexplorer"
        );
    }
}
