use anyhow::{bail, Context, Result};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::archive::{create_tar_gz, write_checksum, write_text};
use crate::target::{Os, Target};

pub const APP_NAME: &str = "NBTPluere";
pub const APP_ID: &str = "org.nbtpluere.NBTPluere";
pub const BINARIES: [&str; 2] = ["nbtpluere", "nbtutil"];
const LINUX_DESKTOP: &str = include_str!("../../../installer/linux/nbtpluere.desktop");
const LINUX_INSTALLER: &str = include_str!("../../../installer/linux/install.sh");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Inno,
    Tar,
    Deb,
    App,
    Dmg,
}

impl Format {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "inno" => Ok(Self::Inno),
            "tar" => Ok(Self::Tar),
            "deb" => Ok(Self::Deb),
            "app" => Ok(Self::App),
            "dmg" => Ok(Self::Dmg),
            _ => bail!("unknown package format '{name}'; expected inno, tar, deb, app, or dmg"),
        }
    }

    pub fn defaults(target: Target) -> Vec<Self> {
        match target.os {
            Os::Windows => vec![Self::Inno],
            Os::Linux => vec![Self::Tar, Self::Deb],
            Os::Macos => vec![Self::App, Self::Dmg],
        }
    }

    pub fn is_valid_for(self, target: Target) -> bool {
        matches!(
            (self, target.os),
            (Self::Inno, Os::Windows)
                | (Self::Tar, Os::Linux | Os::Macos)
                | (Self::Deb, Os::Linux)
                | (Self::App | Self::Dmg, Os::Macos)
        )
    }
}

pub struct PackageContext {
    pub root: PathBuf,
    pub version: String,
    pub target: Target,
    pub binary_dir: PathBuf,
    pub dist_dir: PathBuf,
    pub inno_setup_path: Option<PathBuf>,
}

impl PackageContext {
    pub fn artifact_name(&self, suffix: &str) -> String {
        format!(
            "{APP_NAME}-{}-{}-{suffix}",
            self.version,
            self.target.artifact_suffix()
        )
    }
}

pub fn package(context: &PackageContext, formats: &[Format]) -> Result<Vec<PathBuf>> {
    let mut artifacts = Vec::new();
    for format in formats {
        if !format.is_valid_for(context.target.clone()) {
            bail!(
                "package format '{format:?}' is not valid for target {}",
                context.target.triple
            );
        }
        let artifact = match format {
            Format::Inno => package_inno(context)?,
            Format::Tar => match context.target.os {
                Os::Linux => package_linux_tar(context)?,
                Os::Macos => package_macos_app_tar(context)?,
                Os::Windows => bail!("tar packages are not supported for Windows"),
            },
            Format::Deb => package_linux_deb(context)?,
            Format::App => package_macos_app_tar(context)?,
            Format::Dmg => package_macos_dmg(context)?,
        };
        write_checksum(&artifact)?;
        artifacts.push(artifact);
    }
    Ok(artifacts)
}

fn run(command: &mut Command, description: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("could not start {description}"))?;
    if !status.success() {
        bail!("{description} failed with {status}");
    }
    Ok(())
}

fn reset_dir(path: &Path) -> Result<()> {
    if path.exists() {
        fs::remove_dir_all(path)
            .with_context(|| format!("could not clean staging directory {}", path.display()))?;
    }
    fs::create_dir_all(path)
        .with_context(|| format!("could not create staging directory {}", path.display()))
}

fn copy_file(source: &Path, destination: &Path) -> Result<()> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, destination).with_context(|| {
        format!(
            "could not copy {} to {}",
            source.display(),
            destination.display()
        )
    })?;
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    if !source.exists() {
        return Ok(());
    }
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_tree(&from, &to)?;
        } else if file_type.is_file() {
            copy_file(&from, &to)?;
        }
    }
    Ok(())
}

fn copy_docs(context: &PackageContext, destination: &Path) -> Result<()> {
    copy_file(
        &context.root.join("README.md"),
        &destination.join("README.md"),
    )?;
    copy_file(
        &context.root.join("LICENSE.txt"),
        &destination.join("LICENSE.txt"),
    )?;
    copy_file(
        &context.root.join("LICENSE-MIT.txt"),
        &destination.join("LICENSE-MIT.txt"),
    )?;
    copy_tree(&context.root.join("docs"), &destination.join("docs"))
}

fn staging_dir(context: &PackageContext, kind: &str) -> Result<PathBuf> {
    Ok(context
        .root
        .join("target")
        .join("package")
        .join(&context.target.triple)
        .join(kind))
}

fn copy_binaries(context: &PackageContext, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    for binary in BINARIES {
        let source = context.binary_dir.join(context.target.binary_name(binary));
        let target = destination.join(context.target.binary_name(binary));
        copy_file(&source, &target)?;
        #[cfg(unix)]
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn package_linux_tar(context: &PackageContext) -> Result<PathBuf> {
    let staging = staging_dir(context, "tar")?;
    let root_name = context.artifact_name("portable");
    let stage = staging.join(&root_name);
    reset_dir(&stage)?;

    copy_binaries(context, &stage.join("bin"))?;
    copy_docs(context, &stage.join("share/doc/nbtpluere"))?;
    write_text(
        &stage.join("share/applications/nbtpluere.desktop"),
        LINUX_DESKTOP,
    )?;
    copy_file(
        &context.root.join("crates/nbt-pluere/assets/NBTPluere.png"),
        &stage.join("share/icons/hicolor/256x256/apps/nbtpluere.png"),
    )?;
    let installer = stage.join("install.sh");
    write_text(&installer, LINUX_INSTALLER)?;
    #[cfg(unix)]
    fs::set_permissions(&installer, fs::Permissions::from_mode(0o755))?;

    let output = context.dist_dir.join(format!("{root_name}.tar.gz"));
    create_tar_gz(&stage, &output, &root_name)?;
    Ok(output)
}

fn package_linux_deb(context: &PackageContext) -> Result<PathBuf> {
    let staging = staging_dir(context, "deb")?;
    reset_dir(&staging)?;

    copy_binaries(context, &staging.join("usr/bin"))?;
    copy_docs(context, &staging.join("usr/share/doc/nbtpluere"))?;
    write_text(
        &staging.join("usr/share/applications/nbtpluere.desktop"),
        LINUX_DESKTOP,
    )?;
    copy_file(
        &context.root.join("crates/nbt-pluere/assets/NBTPluere.png"),
        &staging.join("usr/share/icons/hicolor/256x256/apps/nbtpluere.png"),
    )?;
    write_text(&staging.join("DEBIAN/control"), &deb_control(context)?)?;

    let output = context
        .dist_dir
        .join(format!("{}.deb", context.artifact_name("deb")));
    if output.exists() {
        fs::remove_file(&output)?;
    }
    run(
        Command::new("dpkg-deb")
            .arg("--root-owner-group")
            .arg("--build")
            .arg(&staging)
            .arg(&output),
        "dpkg-deb",
    )?;
    Ok(output)
}

fn deb_control(context: &PackageContext) -> Result<String> {
    Ok(format!(
        "Package: nbtpluere\n\
         Version: {version}\n\
         Section: utils\n\
         Priority: optional\n\
         Architecture: {arch}\n\
         Depends: libc6, libgcc-s1\n\
         Maintainer: NBTPluere contributors\n\
         Description: View and edit Minecraft NBT data\n\
         \x20NBTPluere provides a graphical editor and a command-line tool for\n\
         \x20Minecraft NBT files, region files, and schematics.\n",
        version = context.version,
        arch = context.target.deb_arch()?,
    ))
}

fn package_macos_app_tar(context: &PackageContext) -> Result<PathBuf> {
    let app = create_app_bundle(context, "app")?;
    let root_name = context.artifact_name("app");
    let output = context.dist_dir.join(format!("{root_name}.tar.gz"));
    create_tar_gz(
        app.parent().context("app bundle has no parent")?,
        &output,
        &root_name,
    )?;
    Ok(output)
}

fn package_macos_dmg(context: &PackageContext) -> Result<PathBuf> {
    let app = create_app_bundle(context, "dmg-app")?;
    let staging = staging_dir(context, "dmg")?;
    reset_dir(&staging)?;
    let bundled_app = staging.join("NBTPluere.app");
    copy_tree(&app, &bundled_app)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink("/Applications", staging.join("Applications"))?;
    if !cfg!(unix) {
        bail!("DMG packages must be built on macOS");
    }

    let output = context
        .dist_dir
        .join(format!("{}.dmg", context.artifact_name("dmg")));
    if output.exists() {
        fs::remove_file(&output)?;
    }
    run(
        Command::new("hdiutil")
            .arg("create")
            .arg("-volname")
            .arg(format!("{APP_NAME} {}", context.version))
            .arg("-srcfolder")
            .arg(&staging)
            .arg("-ov")
            .arg("-format")
            .arg("UDZO")
            .arg(&output),
        "hdiutil",
    )?;
    Ok(output)
}

fn create_app_bundle(context: &PackageContext, kind: &str) -> Result<PathBuf> {
    let staging = staging_dir(context, kind)?;
    reset_dir(&staging)?;
    let app = staging.join("NBTPluere.app");
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;

    for binary in BINARIES {
        copy_file(
            &context.binary_dir.join(binary),
            &contents.join("MacOS").join(binary),
        )?;
        #[cfg(unix)]
        fs::set_permissions(
            &contents.join("MacOS").join(binary),
            fs::Permissions::from_mode(0o755),
        )?;
    }
    copy_docs(context, &contents.join("Resources"))?;
    create_icns(context, &contents.join("Resources/NBTPluere.icns"))?;
    write_text(
        &contents.join("Info.plist"),
        &macos_info_plist(&context.version),
    )?;

    run(
        Command::new("codesign")
            .arg("--force")
            .arg("--deep")
            .arg("--sign")
            .arg("-")
            .arg(&app),
        "codesign",
    )?;
    Ok(app)
}

fn create_icns(context: &PackageContext, output: &Path) -> Result<()> {
    let iconset = output.with_file_name("NBTPluere.iconset");
    if iconset.exists() {
        fs::remove_dir_all(&iconset)?;
    }
    fs::create_dir_all(&iconset)?;
    let source = context.root.join("crates/nbt-pluere/assets/NBTPluere.png");
    for size in [16, 32, 128, 256, 512] {
        for (actual, label) in [
            (size, format!("{size}x{size}")),
            (size * 2, format!("{size}x{size}@2x")),
        ] {
            run(
                Command::new("sips")
                    .arg("-z")
                    .arg(actual.to_string())
                    .arg(actual.to_string())
                    .arg(&source)
                    .arg("--out")
                    .arg(iconset.join(format!("icon_{label}.png"))),
                "sips",
            )?;
        }
    }
    run(
        Command::new("iconutil")
            .arg("-c")
            .arg("icns")
            .arg(&iconset)
            .arg("-o")
            .arg(output),
        "iconutil",
    )?;
    fs::remove_dir_all(iconset)?;
    Ok(())
}

fn macos_info_plist(version: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
             <key>CFBundleDevelopmentRegion</key><string>en</string>\n\
             <key>CFBundleExecutable</key><string>nbtpluere</string>\n\
             <key>CFBundleIconFile</key><string>NBTPluere.icns</string>\n\
             <key>CFBundleIdentifier</key><string>{APP_ID}</string>\n\
             <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>\n\
             <key>CFBundleName</key><string>{APP_NAME}</string>\n\
             <key>CFBundleDisplayName</key><string>{APP_NAME}</string>\n\
             <key>CFBundlePackageType</key><string>APPL</string>\n\
             <key>CFBundleShortVersionString</key><string>{version}</string>\n\
             <key>CFBundleVersion</key><string>{version}</string>\n\
             <key>LSMinimumSystemVersion</key><string>10.15</string>\n\
             <key>NSHighResolutionCapable</key><true/>\n\
         </dict>\n\
         </plist>\n"
    )
}

fn package_inno(context: &PackageContext) -> Result<PathBuf> {
    fs::create_dir_all(&context.dist_dir)?;
    let compiler = find_inno_setup(context.inno_setup_path.as_deref())?;
    let output = context
        .dist_dir
        .join(format!("{}.exe", context.artifact_name("setup")));
    let binary_dir = context.binary_dir.canonicalize().with_context(|| {
        format!(
            "could not resolve binary directory {}",
            context.binary_dir.display()
        )
    })?;
    let dist_dir = context.dist_dir.canonicalize()?;
    run(
        Command::new(&compiler)
            .arg(format!("/DMyAppVersion={}", context.version))
            .arg(format!(
                "/DMyAppBinaryDir={}",
                inno_path(&binary_dir).display()
            ))
            .arg(format!(
                "/DMyAppOutputDir={}",
                inno_path(&dist_dir).display()
            ))
            .arg(context.root.join("installer/NBTPluere.iss")),
        "Inno Setup compiler",
    )?;
    if !output.is_file() {
        bail!(
            "Inno Setup finished but the expected installer was not created: {}",
            output.display()
        );
    }
    Ok(output)
}

fn inno_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

pub(crate) fn find_inno_setup(explicit: Option<&Path>) -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = explicit {
        candidates.push(if path.is_dir() {
            path.join("ISCC.exe")
        } else {
            path.to_path_buf()
        });
    }
    if let Some(path) = std::env::var_os("ISCC_PATH") {
        candidates.push(PathBuf::from(path));
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for path in std::env::split_paths(&paths) {
            candidates.push(path.join("ISCC.exe"));
        }
    }
    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(path) = std::env::var_os(variable) {
            for edition in ["Inno Setup 6", "Inno Setup 7"] {
                candidates.push(PathBuf::from(path.clone()).join(edition).join("ISCC.exe"));
            }
        }
    }
    let compiler = candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "Inno Setup 6.5 or newer is required; install it with `winget install --id JRSoftware.InnoSetup -e` or pass --inno-setup-path"
            )
        })?;
    compiler
        .canonicalize()
        .context("could not resolve the Inno Setup compiler path")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(target: &str) -> PackageContext {
        PackageContext {
            root: PathBuf::from("."),
            version: "1.2.3".to_owned(),
            target: Target::parse(target).unwrap(),
            binary_dir: PathBuf::from("target/release"),
            dist_dir: PathBuf::from("dist"),
            inno_setup_path: None,
        }
    }

    #[test]
    fn defaults_match_the_host_platform() {
        assert_eq!(
            Format::defaults(Target::parse("x86_64-pc-windows-msvc").unwrap()),
            vec![Format::Inno]
        );
        assert_eq!(
            Format::defaults(Target::parse("x86_64-unknown-linux-gnu").unwrap()),
            vec![Format::Tar, Format::Deb]
        );
        assert_eq!(
            Format::defaults(Target::parse("aarch64-apple-darwin").unwrap()),
            vec![Format::App, Format::Dmg]
        );
    }

    #[test]
    fn rejects_formats_for_the_wrong_platform() {
        assert!(!Format::Deb.is_valid_for(Target::parse("x86_64-apple-darwin").unwrap()));
        assert!(Format::Dmg.is_valid_for(Target::parse("aarch64-apple-darwin").unwrap()));
    }

    #[test]
    fn linux_metadata_is_complete() {
        assert_eq!(APP_NAME, "NBTPluere");
        assert_eq!(APP_ID, "org.nbtpluere.NBTPluere");
        assert!(LINUX_DESKTOP.contains("Name=NBTPluere"));
        assert!(LINUX_DESKTOP.contains("Exec=nbtpluere %F"));
        assert!(LINUX_DESKTOP.contains("Icon=nbtpluere"));
        assert!(LINUX_INSTALLER.contains("install -m 755"));
        let control = deb_control(&context("aarch64-unknown-linux-gnu")).unwrap();
        assert!(control.contains("Package: nbtpluere"));
        assert!(control.contains("Maintainer: NBTPluere contributors"));
        assert!(control.contains("Architecture: arm64"));
        assert!(control.contains("Version: 1.2.3"));
        assert!(control.contains("\n NBTPluere provides"));
        assert!(control.contains("\n Minecraft NBT files"));
    }

    #[test]
    fn inno_paths_strip_windows_verbatim_prefixes() {
        assert_eq!(
            inno_path(Path::new(r"\\?\E:\build\NBTPluere")),
            PathBuf::from(r"E:\build\NBTPluere")
        );
        assert_eq!(
            inno_path(Path::new(r"\\?\UNC\server\share")),
            PathBuf::from(r"\\server\share")
        );
        assert_eq!(
            inno_path(Path::new("/tmp/release")),
            PathBuf::from("/tmp/release")
        );
    }

    #[test]
    fn macos_metadata_uses_the_workspace_version() {
        let plist = macos_info_plist("1.2.3");
        assert!(plist.contains(&format!("<string>{APP_ID}</string>")));
        assert!(plist.contains("<string>1.2.3</string>"));
        assert!(plist.contains("<string>nbtpluere</string>"));
        assert!(plist.contains("<string>NBTPluere</string>"));
        assert!(plist.contains("<string>NBTPluere.icns</string>"));
    }
}
