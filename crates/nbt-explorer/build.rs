use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let installer_dir = manifest_dir.join("../../installer");
    let icon = installer_dir.join("NBTExplorer.ico");
    let resource = manifest_dir.join("NBTExplorer.rc");

    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed={}", resource.display());

    #[cfg(windows)]
    let _ = embed_resource::compile(&resource, embed_resource::NONE);
}
