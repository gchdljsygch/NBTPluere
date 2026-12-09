mod archive;
mod package;
mod target;

use anyhow::{bail, Context, Result};
use package::{Format, PackageContext};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use target::Target;

const HELP: &str = "NBTExplorer cross-platform packaging\n\n\
USAGE:\n    cargo xtask dist [OPTIONS]\n    cargo xtask doctor\n\n\
OPTIONS:\n    --skip-build             Package existing release binaries\n    --target <TRIPLE>        Target triple (defaults to the Rust host)\n    --formats <LIST>         Comma-separated formats: inno,tar,deb,app,dmg\n    --output-dir <DIR>       Artifact directory (defaults to dist)\n    --inno-setup-path <PATH> Explicit Inno Setup compiler path\n    -h, --help               Print this help\n";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let root = find_root()?;
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "dist".to_owned());
    match command.as_str() {
        "dist" => dist(&root, args),
        "doctor" => doctor(&root),
        "-h" | "--help" | "help" => {
            print!("{HELP}");
            Ok(())
        }
        other => bail!("unknown command '{other}'; run `cargo xtask --help`"),
    }
}

#[derive(Default)]
struct DistOptions {
    skip_build: bool,
    target: Option<String>,
    formats: Option<Vec<Format>>,
    output_dir: Option<PathBuf>,
    inno_setup_path: Option<PathBuf>,
}

fn dist(root: &Path, mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut options = DistOptions::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--skip-build" => options.skip_build = true,
            "--target" => options.target = Some(next_value(&mut args, "--target")?),
            "--formats" => {
                let value = next_value(&mut args, "--formats")?;
                options.formats = Some(parse_formats(&value)?);
            }
            "--output-dir" => {
                options.output_dir = Some(PathBuf::from(next_value(&mut args, "--output-dir")?));
            }
            "--inno-setup-path" => {
                options.inno_setup_path =
                    Some(PathBuf::from(next_value(&mut args, "--inno-setup-path")?));
            }
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(());
            }
            _ if arg.starts_with("--target=") => {
                options.target = Some(arg["--target=".len()..].to_owned());
            }
            _ if arg.starts_with("--formats=") => {
                options.formats = Some(parse_formats(&arg["--formats=".len()..])?);
            }
            _ if arg.starts_with("--output-dir=") => {
                options.output_dir = Some(PathBuf::from(&arg["--output-dir=".len()..]));
            }
            _ if arg.starts_with("--inno-setup-path=") => {
                options.inno_setup_path = Some(PathBuf::from(&arg["--inno-setup-path=".len()..]));
            }
            _ => bail!("unknown option '{arg}'; run `cargo xtask dist --help`"),
        }
    }

    let host = Target::host()?;
    let target = match options.target {
        Some(triple) => Target::parse(&triple)?,
        None => host.clone(),
    };
    if target.os != host.os {
        bail!(
            "target {} must be packaged on {:?}; cross-OS packaging is not supported",
            target.triple,
            host.os
        );
    }

    let formats = options
        .formats
        .unwrap_or_else(|| Format::defaults(target.clone()));
    if formats.is_empty() {
        bail!("at least one package format is required");
    }
    let binary_dir = target.default_binary_dir(root, &host);
    if !options.skip_build {
        build(root, &target, &host)?;
    }
    verify_binaries(&binary_dir, &target)?;

    let dist_dir = options
        .output_dir
        .map(|path| {
            if path.is_absolute() {
                path
            } else {
                root.join(path)
            }
        })
        .unwrap_or_else(|| root.join("dist"));
    fs::create_dir_all(&dist_dir)?;

    let context = PackageContext {
        root: root.to_path_buf(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        target: target.clone(),
        binary_dir,
        dist_dir: dist_dir.clone(),
        inno_setup_path: options.inno_setup_path,
    };
    println!(
        "Packaging {APP_NAME} {version} for {target}...",
        APP_NAME = package::APP_NAME,
        version = context.version,
        target = target.triple
    );
    let artifacts = package::package(&context, &formats)?;
    write_sha256sums(&dist_dir, &artifacts)?;

    for artifact in artifacts {
        println!("Artifact: {}", artifact.display());
    }
    println!("Checksums: {}", dist_dir.join("SHA256SUMS").display());
    Ok(())
}

fn next_value(args: &mut impl Iterator<Item = String>, option: &str) -> Result<String> {
    args.next()
        .with_context(|| format!("{option} requires a value"))
}

fn parse_formats(value: &str) -> Result<Vec<Format>> {
    let mut formats = Vec::new();
    for name in value
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let format = Format::parse(name)?;
        if !formats.contains(&format) {
            formats.push(format);
        }
    }
    if formats.is_empty() {
        bail!("--formats must contain at least one format");
    }
    Ok(formats)
}

fn build(root: &Path, target: &Target, host: &Target) -> Result<()> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .arg("build")
        .arg("--release")
        .arg("-p")
        .arg("nbt-explorer")
        .arg("-p")
        .arg("nbt-util");
    if target != host {
        command.arg("--target").arg(&target.triple);
    }
    let status = command
        .status()
        .context("could not start cargo build --release")?;
    if !status.success() {
        bail!("cargo build --release failed with {status}");
    }
    Ok(())
}

fn verify_binaries(binary_dir: &Path, target: &Target) -> Result<()> {
    for binary in package::BINARIES {
        let path = binary_dir.join(target.binary_name(binary));
        if !path.is_file() {
            bail!(
                "missing build output: {}; run without --skip-build first",
                path.display()
            );
        }
    }
    Ok(())
}

fn write_sha256sums(directory: &Path, artifacts: &[PathBuf]) -> Result<()> {
    let mut entries = artifacts
        .iter()
        .map(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .context("artifact name is not valid UTF-8")?;
            Ok(format!("{}  {name}", archive::sha256_file(path)?))
        })
        .collect::<Result<Vec<_>>>()?;
    entries.sort();
    let path = directory.join("SHA256SUMS");
    archive::write_text(&path, &format!("{}\n", entries.join("\n")))
}

fn doctor(root: &Path) -> Result<()> {
    let host = Target::host()?;
    println!("Host target: {}", host.triple);
    println!("Repository:   {}", root.display());
    let mut required = vec!["cargo", "rustc"];
    match host.os {
        target::Os::Windows => {}
        target::Os::Linux => required.push("dpkg-deb"),
        target::Os::Macos => required.extend(["sips", "iconutil", "hdiutil", "codesign"]),
    }
    let mut missing = Vec::new();
    for tool in required {
        if find_on_path(tool).is_some() {
            println!("[ok] {tool}");
        } else {
            println!("[missing] {tool}");
            missing.push(tool);
        }
    }
    if host.os == target::Os::Windows {
        match package::find_inno_setup(None) {
            Ok(path) => println!("[ok] Inno Setup: {}", path.display()),
            Err(_) => {
                println!("[missing] Inno Setup");
                missing.push("ISCC.exe");
            }
        }
    }
    if missing.is_empty() {
        println!("All required packaging tools are available.");
        Ok(())
    } else {
        bail!("missing required tools: {}", missing.join(", "))
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    let names = if cfg!(windows) {
        vec![name.to_owned(), format!("{name}.exe")]
    } else {
        vec![name.to_owned()]
    };
    env::split_paths(&paths).find_map(|directory| {
        names.iter().find_map(|name| {
            let candidate = directory.join(name);
            candidate.is_file().then_some(candidate)
        })
    })
}

fn find_root() -> Result<PathBuf> {
    let current = env::current_dir().context("could not determine the current directory")?;
    current
        .ancestors()
        .find(|path| {
            path.join("Cargo.toml").is_file() && path.join("crates/xtask/Cargo.toml").is_file()
        })
        .map(Path::to_path_buf)
        .ok_or_else(|| anyhow::anyhow!("could not find the workspace Cargo.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_deduplicates_formats() {
        let formats = parse_formats("tar, deb,tar").unwrap();
        assert_eq!(formats, vec![Format::Tar, Format::Deb]);
    }

    #[test]
    fn rejects_empty_format_lists() {
        assert!(parse_formats(" , ").is_err());
        assert!(parse_formats("unknown").is_err());
    }
}
